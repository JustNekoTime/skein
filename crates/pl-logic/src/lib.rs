//! M5: минимальный Prolog-движок над AST-термами.
//!
//! Реализует DFS с унификацией/occurs check, cut, negation-as-failure,
//! арифметический `is` и наивную табилизацию (answer tables + fixpoint).

use std::collections::{HashMap, HashSet};

use pl_ast::{Expr, Item, LogicGoal, LogicTerm, RelDecl, UnOp};

#[derive(Clone, Debug)]
pub struct Relation {
    pub name: String,
    pub arity: usize,
    pub clauses: Vec<Clause>,
    pub tabled: bool,
    /// Индекс клауз по ground-значению первого аргумента.
    pub first_index: HashMap<String, Vec<usize>>,
}

#[derive(Clone, Debug)]
pub struct Clause {
    pub head: Vec<LogicTerm>,
    pub body: LogicGoal,
}

#[derive(Clone, Debug, Default)]
pub struct LogicProgram {
    pub relations: HashMap<String, Relation>,
}

impl LogicProgram {
    pub fn collect(items: &[Item]) -> Result<Self, String> {
        let mut relations = HashMap::new();
        collect_relations(items, &mut relations)?;
        collect_facts(items, &mut relations)?;
        collect_tables(items, &mut relations)?;
        for relation in relations.values_mut() {
            rebuild_index(relation);
        }
        Ok(Self { relations })
    }

    pub fn solve(&self, goal: &LogicGoal) -> Result<Vec<HashMap<String, LogicTerm>>, String> {
        let mut solver = Solver::new(&self.relations);
        solver.compute_tables()?;
        let mut results = Vec::new();
        let mut cut = false;
        solver.prove(goal, &Subst::default(), &mut results, &mut cut, 0, None)?;
        let vars = query_variable_names(goal);
        let mut solutions = Vec::new();
        for subst in results {
            let mut bindings = HashMap::new();
            let mut complete = true;
            for name in &vars {
                let resolved = resolve_term(
                    &LogicTerm::Var {
                        name: name.clone(),
                        query: true,
                        span: default_span(),
                    },
                    &subst,
                );
                if matches!(resolved, LogicTerm::Var { .. }) {
                    complete = false;
                    break;
                }
                bindings.insert(name.clone(), resolved);
            }
            if complete {
                solutions.push(bindings);
            }
        }
        Ok(solutions)
    }
}

fn default_span() -> pl_lexer::Span {
    pl_lexer::Span::default()
}

fn collect_relations(
    items: &[Item],
    relations: &mut HashMap<String, Relation>,
) -> Result<(), String> {
    for item in items {
        match item {
            Item::Rel(decl) => add_relation(decl, relations)?,
            Item::Mod(module) => collect_relations(&module.items, relations)?,
            _ => {}
        }
    }
    Ok(())
}

fn add_relation(decl: &RelDecl, relations: &mut HashMap<String, Relation>) -> Result<(), String> {
    let arity = decl.params.len();
    let entry = relations
        .entry(decl.name.name.clone())
        .or_insert_with(|| Relation {
            name: decl.name.name.clone(),
            arity,
            clauses: Vec::new(),
            tabled: false,
            first_index: HashMap::new(),
        });
    if entry.arity != arity {
        return Err(format!(
            "отношение `{}` объявлено с арностью {arity}, ранее было {}",
            decl.name.name, entry.arity
        ));
    }
    let head: Vec<LogicTerm> = decl
        .params
        .iter()
        .enumerate()
        .map(|(index, param)| {
            let name = param
                .name
                .as_ref()
                .map(|name| name.name.clone())
                .unwrap_or_else(|| format!("__{}_{index}", decl.name.name));
            LogicTerm::Var {
                name,
                query: false,
                span: param.span,
            }
        })
        .collect();
    let name = decl.name.name.clone();
    for body in &decl.clauses {
        relations
            .get_mut(&name)
            .expect("relation inserted")
            .clauses
            .push(Clause {
                head: head.clone(),
                body: body.clone(),
            });
    }
    Ok(())
}

fn collect_facts(items: &[Item], relations: &mut HashMap<String, Relation>) -> Result<(), String> {
    for item in items {
        match item {
            Item::Fact(fact) => {
                let Some(relation) = relations.get_mut(&fact.name.name) else {
                    return Err(format!(
                        "факт для неизвестного отношения `{}`",
                        fact.name.name
                    ));
                };
                if relation.arity != fact.args.len() {
                    return Err(format!(
                        "факт `{}` ожидает {} аргументов, получено {}",
                        fact.name.name,
                        relation.arity,
                        fact.args.len()
                    ));
                }
                relation.clauses.push(Clause {
                    head: fact.args.clone(),
                    body: LogicGoal::True { span: fact.span },
                });
            }
            Item::Mod(module) => collect_facts(&module.items, relations)?,
            _ => {}
        }
    }
    Ok(())
}

fn collect_tables(items: &[Item], relations: &mut HashMap<String, Relation>) -> Result<(), String> {
    for item in items {
        match item {
            Item::Table(table) => {
                let Some(relation) = relations.get_mut(&table.name.name) else {
                    return Err(format!(
                        "table для неизвестного отношения `{}`",
                        table.name.name
                    ));
                };
                if relation.arity != table.arity {
                    return Err(format!(
                        "table `{}` ожидает арность {}, отношение имеет {}",
                        table.name.name, table.arity, relation.arity
                    ));
                }
                relation.tabled = true;
            }
            Item::Mod(module) => collect_tables(&module.items, relations)?,
            _ => {}
        }
    }
    Ok(())
}

pub fn query_variable_names(goal: &LogicGoal) -> Vec<String> {
    fn push_term(term: &LogicTerm, vars: &mut Vec<String>) {
        match term {
            LogicTerm::Var {
                name, query: true, ..
            } => {
                if !vars.contains(name) {
                    vars.push(name.clone());
                }
            }
            LogicTerm::List { items, .. } => {
                for item in items {
                    push_term(item, vars);
                }
            }
            LogicTerm::Record { fields, .. } => {
                for (_, value) in fields {
                    push_term(value, vars);
                }
            }
            _ => {}
        }
    }
    fn visit(goal: &LogicGoal, vars: &mut Vec<String>) {
        match goal {
            LogicGoal::Atom { args, .. } => {
                for arg in args {
                    push_term(arg, vars);
                }
            }
            LogicGoal::And { goals, .. } | LogicGoal::Or { goals, .. } => {
                for goal in goals {
                    visit(goal, vars);
                }
            }
            LogicGoal::Not { goal, .. } => visit(goal, vars),
            LogicGoal::Is { .. } | LogicGoal::Cut { .. } | LogicGoal::True { .. } => {}
        }
    }
    let mut vars = Vec::new();
    visit(goal, &mut vars);
    vars
}

#[derive(Clone, Debug, Default)]
struct Subst {
    bindings: HashMap<String, LogicTerm>,
}

impl Subst {
    fn bind(&mut self, name: &str, term: LogicTerm) -> bool {
        if occurs(name, &term, self) {
            return false;
        }
        self.bindings.insert(name.to_string(), term);
        true
    }
}

fn occurs(name: &str, term: &LogicTerm, subst: &Subst) -> bool {
    match resolve_term(term, subst) {
        LogicTerm::Var { name: other, .. } => name == other,
        LogicTerm::List { items, .. } => items.iter().any(|item| occurs(name, item, subst)),
        LogicTerm::Record { fields, .. } => {
            fields.iter().any(|(_, value)| occurs(name, value, subst))
        }
        _ => false,
    }
}

fn resolve_term(term: &LogicTerm, subst: &Subst) -> LogicTerm {
    let mut current = term.clone();
    let mut seen = HashSet::new();
    while let LogicTerm::Var { name, .. } = current.clone() {
        if !seen.insert(name.clone()) {
            break;
        }
        let Some(next) = subst.bindings.get(&name).cloned() else {
            break;
        };
        current = next;
    }
    match current {
        LogicTerm::List { items, span } => LogicTerm::List {
            items: items.iter().map(|item| resolve_term(item, subst)).collect(),
            span,
        },
        LogicTerm::Record { fields, span } => LogicTerm::Record {
            fields: fields
                .iter()
                .map(|(name, value)| (name.clone(), resolve_term(value, subst)))
                .collect(),
            span,
        },
        other => other,
    }
}

fn unify(left: &LogicTerm, right: &LogicTerm, subst: &mut Subst) -> bool {
    let left = resolve_term(left, subst);
    let right = resolve_term(right, subst);
    match (&left, &right) {
        (LogicTerm::Var { name: a, .. }, LogicTerm::Var { name: b, .. }) if a == b => true,
        (LogicTerm::Var { name, .. }, _) => subst.bind(name, right.clone()),
        (_, LogicTerm::Var { name, .. }) => subst.bind(name, left.clone()),
        (LogicTerm::Int { value: a, .. }, LogicTerm::Int { value: b, .. }) => a == b,
        (LogicTerm::Float { value: a, .. }, LogicTerm::Float { value: b, .. }) => a == b,
        (LogicTerm::Str { value: a, .. }, LogicTerm::Str { value: b, .. }) => a == b,
        (LogicTerm::Bool { value: a, .. }, LogicTerm::Bool { value: b, .. }) => a == b,
        (LogicTerm::Atom { name: a, .. }, LogicTerm::Atom { name: b, .. }) => a == b,
        (LogicTerm::Unit { .. }, LogicTerm::Unit { .. }) => true,
        (LogicTerm::List { items: a, .. }, LogicTerm::List { items: b, .. }) => {
            a.len() == b.len() && a.iter().zip(b.iter()).all(|(a, b)| unify(a, b, subst))
        }
        (LogicTerm::Record { fields: a, .. }, LogicTerm::Record { fields: b, .. }) => {
            a.len() == b.len()
                && a.iter().all(|(name, value)| {
                    b.iter()
                        .find(|(other, _)| other == name)
                        .is_some_and(|(_, other)| unify(value, other, subst))
                })
        }
        _ => false,
    }
}

fn collect_tabled_deps(
    goal: &LogicGoal,
    negative: bool,
    relations: &HashMap<String, Relation>,
    edges: &mut Vec<(String, bool)>,
    visiting: &mut HashSet<(String, bool)>,
) {
    match goal {
        LogicGoal::Atom { name, .. } => {
            let Some(relation) = relations.get(name) else {
                return;
            };
            if relation.tabled {
                if !edges
                    .iter()
                    .any(|(target, sign)| target == name && *sign == negative)
                {
                    edges.push((name.clone(), negative));
                }
                return;
            }
            if !visiting.insert((name.clone(), negative)) {
                return;
            }
            for clause in &relation.clauses {
                collect_tabled_deps(&clause.body, negative, relations, edges, visiting);
            }
            visiting.remove(&(name.clone(), negative));
        }
        LogicGoal::And { goals, .. } | LogicGoal::Or { goals, .. } => {
            for goal in goals {
                collect_tabled_deps(goal, negative, relations, edges, visiting);
            }
        }
        LogicGoal::Not { goal, .. } => {
            collect_tabled_deps(goal, !negative, relations, edges, visiting);
        }
        LogicGoal::Is { .. } | LogicGoal::Cut { .. } | LogicGoal::True { .. } => {}
    }
}

struct DeltaContext<'a> {
    target: usize,
    rows: &'a HashMap<String, Vec<Vec<LogicTerm>>>,
    stratum: &'a HashSet<String>,
}

fn collect_positive_tabled_atoms(
    goal: &LogicGoal,
    stratum: &HashSet<String>,
    out: &mut Vec<usize>,
) {
    match goal {
        LogicGoal::Atom { name, .. } => {
            if stratum.contains(name) {
                out.push(goal as *const LogicGoal as usize);
            }
        }
        LogicGoal::And { goals, .. } | LogicGoal::Or { goals, .. } => {
            for goal in goals {
                collect_positive_tabled_atoms(goal, stratum, out);
            }
        }
        LogicGoal::Not { .. }
        | LogicGoal::Is { .. }
        | LogicGoal::Cut { .. }
        | LogicGoal::True { .. } => {}
    }
}

#[derive(Clone)]
enum SlgTask {
    Goal(LogicGoal),
    AddAnswer { table: String, head: Vec<LogicTerm> },
}

#[derive(Clone)]
struct SlgFrame {
    tasks: Vec<SlgTask>,
    subst: Subst,
    depth: usize,
}

#[derive(Clone)]
struct SlgWaiter {
    args: Vec<LogicTerm>,
    tasks: Vec<SlgTask>,
    subst: Subst,
    depth: usize,
}

struct SlgRelation {
    answers: Vec<Vec<LogicTerm>>,
    complete: bool,
    waiters: Vec<SlgWaiter>,
}

/// Top-down SLG для позитивных страт: таблизация по отношению,
/// приостановка продолжений на рекурсивных подцелях и возобновление
/// при каждом новом ответе. Cut/not сюда не попадают (fallback ниже).
struct SlgEngine<'a> {
    relations: &'a HashMap<String, Relation>,
    tables: &'a mut HashMap<String, Vec<Vec<LogicTerm>>>,
    subgoals: HashMap<String, SlgRelation>,
    frames: Vec<SlgFrame>,
    steps: usize,
    calls: usize,
}

impl<'a> SlgEngine<'a> {
    fn new(
        relations: &'a HashMap<String, Relation>,
        tables: &'a mut HashMap<String, Vec<Vec<LogicTerm>>>,
    ) -> Self {
        Self {
            relations,
            tables,
            subgoals: HashMap::new(),
            frames: Vec::new(),
            steps: 0,
            calls: 0,
        }
    }

    fn compute(&mut self, names: &[String]) -> Result<(), String> {
        for name in names {
            self.ensure_subgoal(name)?;
        }
        while let Some(mut frame) = self.frames.pop() {
            self.steps += 1;
            if self.steps > 5_000_000 {
                return Err("слишком большой логический поиск (лимит шагов)".into());
            }
            if frame.tasks.is_empty() {
                continue;
            }
            let task = frame.tasks.remove(0);
            match task {
                SlgTask::Goal(goal) => {
                    self.step_goal(goal, frame.tasks, frame.subst, frame.depth)?;
                }
                SlgTask::AddAnswer { table, head } => {
                    self.step_add_answer(&table, &head, &frame.subst)?;
                }
            }
        }
        for name in names {
            if let Some(relation) = self.subgoals.get_mut(name) {
                relation.complete = true;
                relation.answers.sort_by(|left, right| {
                    let left: Vec<String> = left.iter().map(term_key).collect();
                    let right: Vec<String> = right.iter().map(term_key).collect();
                    left.cmp(&right)
                });
                self.tables.insert(name.clone(), relation.answers.clone());
            }
        }
        Ok(())
    }

    fn push_frame(&mut self, tasks: Vec<SlgTask>, subst: Subst, depth: usize) {
        self.frames.push(SlgFrame {
            tasks,
            subst,
            depth,
        });
    }

    fn ensure_subgoal(&mut self, name: &str) -> Result<(), String> {
        if self.subgoals.contains_key(name) {
            return Ok(());
        }
        let relation = self
            .relations
            .get(name)
            .ok_or_else(|| format!("неизвестное отношение `{name}`"))?
            .clone();
        let args: Vec<LogicTerm> = (0..relation.arity)
            .map(|index| LogicTerm::Var {
                name: format!("__slg{index}"),
                query: false,
                span: default_span(),
            })
            .collect();
        self.subgoals.insert(
            name.to_string(),
            SlgRelation {
                answers: Vec::new(),
                complete: false,
                waiters: Vec::new(),
            },
        );
        let mut frames = Vec::new();
        for clause in &relation.clauses {
            let (head, body) = rename_clause(&clause.head, &clause.body, self.calls);
            self.calls += 1;
            let mut subst = Subst::default();
            if head
                .iter()
                .zip(args.iter())
                .all(|(head, arg)| unify(head, arg, &mut subst))
            {
                frames.push(SlgFrame {
                    tasks: vec![
                        SlgTask::Goal(body),
                        SlgTask::AddAnswer {
                            table: name.to_string(),
                            head,
                        },
                    ],
                    subst,
                    depth: 0,
                });
            }
        }
        for frame in frames.into_iter().rev() {
            self.frames.push(frame);
        }
        Ok(())
    }

    fn step_goal(
        &mut self,
        goal: LogicGoal,
        rest: Vec<SlgTask>,
        subst: Subst,
        depth: usize,
    ) -> Result<(), String> {
        if depth > 512 {
            return Err("слишком глубокая логическая резолюция".into());
        }
        match goal {
            LogicGoal::True { .. } => {
                if !rest.is_empty() {
                    self.push_frame(rest, subst, depth);
                }
            }
            LogicGoal::And { goals, .. } => {
                let mut tasks: Vec<SlgTask> = goals.into_iter().map(SlgTask::Goal).collect();
                tasks.extend(rest);
                self.push_frame(tasks, subst, depth);
            }
            LogicGoal::Or { goals, .. } => {
                for branch in goals.into_iter().rev() {
                    let mut tasks = vec![SlgTask::Goal(branch)];
                    tasks.extend(rest.clone());
                    self.push_frame(tasks, subst.clone(), depth);
                }
            }
            LogicGoal::Is { target, expr, span } => {
                let value = eval_arith(&expr, &subst)
                    .map_err(|error| format!("{error} (строка {})", span.start))?;
                let mut subst = subst;
                if unify(&target, &value, &mut subst) {
                    self.push_frame(rest, subst, depth);
                }
            }
            LogicGoal::Atom { name, args, span } => {
                let relation = self.relations.get(&name).ok_or_else(|| {
                    format!("неизвестное отношение `{name}` (строка {})", span.start)
                })?;
                if relation.arity != args.len() {
                    return Err(format!(
                        "отношение `{name}` ожидает {} аргументов, получено {} (строка {})",
                        relation.arity,
                        args.len(),
                        span.start
                    ));
                }
                if relation.tabled {
                    self.step_tabled_atom(&name, args, rest, subst, depth)?;
                } else {
                    self.step_plain_atom(&name, &args, rest, subst, depth)?;
                }
            }
            LogicGoal::Cut { .. } | LogicGoal::Not { .. } => {
                return Err("SLG-движок не поддерживает cut/not".into());
            }
        }
        Ok(())
    }

    fn step_tabled_atom(
        &mut self,
        name: &str,
        args: Vec<LogicTerm>,
        rest: Vec<SlgTask>,
        subst: Subst,
        depth: usize,
    ) -> Result<(), String> {
        self.ensure_subgoal(name)?;
        let answers = self
            .subgoals
            .get(name)
            .map(|relation| relation.answers.clone())
            .unwrap_or_default();
        for row in answers {
            let row = freshen_terms(&row, self.calls);
            self.calls += 1;
            let mut subst = subst.clone();
            if row
                .iter()
                .zip(args.iter())
                .all(|(row, arg)| unify(row, arg, &mut subst))
            {
                self.push_frame(rest.clone(), subst, depth + 1);
            }
        }
        let complete = self
            .subgoals
            .get(name)
            .is_some_and(|relation| relation.complete);
        if !complete {
            self.subgoals
                .get_mut(name)
                .expect("subgoal")
                .waiters
                .push(SlgWaiter {
                    args,
                    tasks: rest,
                    subst,
                    depth: depth + 1,
                });
        }
        Ok(())
    }

    fn step_plain_atom(
        &mut self,
        name: &str,
        args: &[LogicTerm],
        rest: Vec<SlgTask>,
        subst: Subst,
        depth: usize,
    ) -> Result<(), String> {
        let relation = self.relations.get(name).expect("relation").clone();
        for clause in relation.clauses.iter().rev() {
            let (head, body) = rename_clause(&clause.head, &clause.body, self.calls);
            self.calls += 1;
            let mut subst = subst.clone();
            if head
                .iter()
                .zip(args.iter())
                .all(|(head, arg)| unify(head, arg, &mut subst))
            {
                let mut tasks = vec![SlgTask::Goal(body)];
                tasks.extend(rest.clone());
                self.push_frame(tasks, subst, depth + 1);
            }
        }
        Ok(())
    }

    fn step_add_answer(
        &mut self,
        table: &str,
        head: &[LogicTerm],
        subst: &Subst,
    ) -> Result<(), String> {
        let row: Vec<LogicTerm> = head.iter().map(|term| resolve_term(term, subst)).collect();
        let row = canonicalize_terms(&row);
        let waiters = {
            let Some(relation) = self.subgoals.get_mut(table) else {
                return Ok(());
            };
            if relation
                .answers
                .iter()
                .any(|existing| existing == &row || row_subsumes(existing, &row))
            {
                return Ok(());
            }
            relation
                .answers
                .retain(|existing| !row_subsumes(&row, existing));
            relation.answers.push(row.clone());
            relation.waiters.clone()
        };
        for waiter in waiters {
            let row = freshen_terms(&row, self.calls);
            self.calls += 1;
            let mut subst = waiter.subst.clone();
            if row
                .iter()
                .zip(waiter.args.iter())
                .all(|(row, arg)| unify(row, arg, &mut subst))
            {
                self.push_frame(waiter.tasks, subst, waiter.depth);
            }
        }
        Ok(())
    }
}

struct Solver<'a> {
    relations: &'a HashMap<String, Relation>,
    tables: HashMap<String, Vec<Vec<LogicTerm>>>,
    steps: usize,
    calls: usize,
}

impl<'a> Solver<'a> {
    fn new(relations: &'a HashMap<String, Relation>) -> Self {
        Self {
            relations,
            tables: HashMap::new(),
            steps: 0,
            calls: 0,
        }
    }

    fn compute_tables(&mut self) -> Result<(), String> {
        let mut tabled: Vec<String> = self
            .relations
            .values()
            .filter(|relation| relation.tabled)
            .map(|relation| relation.name.clone())
            .collect();
        tabled.sort();
        for name in &tabled {
            self.tables.entry(name.clone()).or_default();
        }
        let strata = self.table_strata(&tabled)?;
        let mut groups: std::collections::BTreeMap<usize, Vec<String>> =
            std::collections::BTreeMap::new();
        for (name, stratum) in strata {
            groups.entry(stratum).or_default().push(name);
        }
        for names in groups.values() {
            self.compute_group(names)?;
        }
        self.compact_tables();
        Ok(())
    }

    fn compact_tables(&mut self) {
        for rows in self.tables.values_mut() {
            let compacted = compact_rows(std::mem::take(rows));
            *rows = compacted;
        }
    }

    /// Полу-наивный fixpoint для одного stratum: сначала базовые ответы,
    /// затем дельта-итерации. Каждая tabled-цель в теле может быть
    /// выбрана как «дельта»-вхождение; это SLG-подобная инкрементальная
    /// достройка вместо повторного полного перебора.
    fn compute_group(&mut self, names: &[String]) -> Result<(), String> {
        if self.stratum_is_slg_eligible(names) {
            let mut engine = SlgEngine::new(self.relations, &mut self.tables);
            engine.compute(names)?;
            self.steps += engine.steps;
            return Ok(());
        }
        let stratum: HashSet<String> = names.iter().cloned().collect();
        let mut delta: HashMap<String, Vec<Vec<LogicTerm>>> = HashMap::new();
        for name in names {
            let relation = self.relations.get(name).expect("tabled relation").clone();
            for clause in &relation.clauses {
                let mut results = Vec::new();
                let mut cut = false;
                self.prove(
                    &clause.body,
                    &Subst::default(),
                    &mut results,
                    &mut cut,
                    0,
                    None,
                )?;
                let added = self.add_rows(name, clause, &results);
                if !added.is_empty() {
                    delta.entry(name.clone()).or_default().extend(added);
                }
            }
        }
        while !delta.is_empty() {
            let mut next_delta: HashMap<String, Vec<Vec<LogicTerm>>> = HashMap::new();
            for name in names {
                let relation = self.relations.get(name).expect("tabled relation").clone();
                for clause in &relation.clauses {
                    let mut occurrences = Vec::new();
                    collect_positive_tabled_atoms(&clause.body, &stratum, &mut occurrences);
                    for target in occurrences {
                        let context = DeltaContext {
                            target,
                            rows: &delta,
                            stratum: &stratum,
                        };
                        let mut results = Vec::new();
                        let mut cut = false;
                        self.prove(
                            &clause.body,
                            &Subst::default(),
                            &mut results,
                            &mut cut,
                            0,
                            Some(&context),
                        )?;
                        let added = self.add_rows(name, clause, &results);
                        if !added.is_empty() {
                            next_delta.entry(name.clone()).or_default().extend(added);
                        }
                    }
                }
            }
            delta = next_delta;
        }
        Ok(())
    }

    fn stratum_is_slg_eligible(&self, names: &[String]) -> bool {
        let mut visited = HashSet::new();
        names
            .iter()
            .all(|name| !self.relation_has_control(name, &mut visited))
    }

    fn relation_has_control(&self, name: &str, visited: &mut HashSet<String>) -> bool {
        if !visited.insert(name.to_string()) {
            return false;
        }
        self.relations.get(name).is_some_and(|relation| {
            relation
                .clauses
                .iter()
                .any(|clause| self.goal_has_control(&clause.body, visited))
        })
    }

    fn goal_has_control(&self, goal: &LogicGoal, visited: &mut HashSet<String>) -> bool {
        match goal {
            LogicGoal::Not { .. } | LogicGoal::Cut { .. } => true,
            LogicGoal::Atom { name, .. } => self.relation_has_control(name, visited),
            LogicGoal::And { goals, .. } | LogicGoal::Or { goals, .. } => goals
                .iter()
                .any(|goal| self.goal_has_control(goal, visited)),
            LogicGoal::Is { .. } | LogicGoal::True { .. } => false,
        }
    }

    fn add_rows(&mut self, name: &str, clause: &Clause, results: &[Subst]) -> Vec<Vec<LogicTerm>> {
        let mut added = Vec::new();
        for subst in results {
            let row: Vec<LogicTerm> = clause
                .head
                .iter()
                .map(|term| resolve_term(term, subst))
                .collect();
            let row = canonicalize_terms(&row);
            let table = self.tables.get_mut(name).expect("table");
            if table
                .iter()
                .any(|existing| existing == &row || row_subsumes(existing, &row))
            {
                continue;
            }
            // Answer restraint: a new general answer immediately prunes
            // more specific rows already in the table.
            table.retain(|existing| !row_subsumes(&row, existing));
            table.push(row.clone());
            added.push(row);
        }
        added
    }

    /// Стратификация таблиц: отрицательная зависимость R -> S требует
    /// stratum(R) > stratum(S). Так `not` видит уже достроенную таблицу,
    /// а не частичный fixpoint (SLG-подобная отложенная негация).
    fn table_strata(&self, tabled: &[String]) -> Result<HashMap<String, usize>, String> {
        let mut deps: HashMap<String, Vec<(String, bool)>> = HashMap::new();
        for name in tabled {
            let relation = self.relations.get(name).expect("tabled relation");
            let mut edges = Vec::new();
            let mut visiting = HashSet::new();
            for clause in &relation.clauses {
                collect_tabled_deps(
                    &clause.body,
                    false,
                    self.relations,
                    &mut edges,
                    &mut visiting,
                );
            }
            deps.insert(name.clone(), edges);
        }
        let mut strata: HashMap<String, usize> =
            tabled.iter().map(|name| (name.clone(), 0)).collect();
        for _ in 0..=tabled.len() {
            let mut changed = false;
            for (name, edges) in &deps {
                for (target, negative) in edges {
                    let Some(target_stratum) = strata.get(target).copied() else {
                        continue;
                    };
                    let required = target_stratum + usize::from(*negative);
                    let current = strata.get_mut(name).expect("stratum");
                    if *current < required {
                        *current = required;
                        changed = true;
                    }
                }
            }
            if !changed {
                let mut result = HashMap::new();
                for name in tabled {
                    result.insert(name.clone(), strata[name]);
                }
                return Ok(result);
            }
        }
        Err("негативный цикл в таблицах: программа не стратифицирована".into())
    }

    fn prove(
        &mut self,
        goal: &LogicGoal,
        base: &Subst,
        results: &mut Vec<Subst>,
        cut: &mut bool,
        depth: usize,
        delta: Option<&DeltaContext>,
    ) -> Result<(), String> {
        if depth > 512 {
            return Err("слишком глубокая логическая резолюция".into());
        }
        self.steps += 1;
        if self.steps > 5_000_000 {
            return Err("слишком большой логический поиск (лимит шагов)".into());
        }
        match goal {
            LogicGoal::True { .. } => {
                results.push(base.clone());
                Ok(())
            }
            LogicGoal::Cut { .. } => {
                results.push(base.clone());
                *cut = true;
                Ok(())
            }
            LogicGoal::Atom { name, args, span } => {
                let pointer = goal as *const LogicGoal as usize;
                self.prove_atom(name, args, *span, base, results, depth, pointer, delta)
            }
            LogicGoal::And { goals, .. } => {
                self.prove_sequence(goals, base, results, cut, depth, delta)
            }
            LogicGoal::Or { goals, .. } => {
                for goal in goals {
                    let mut branch_results = Vec::new();
                    let mut branch_cut = false;
                    self.prove(
                        goal,
                        base,
                        &mut branch_results,
                        &mut branch_cut,
                        depth + 1,
                        delta,
                    )?;
                    results.extend(branch_results);
                    if branch_cut {
                        *cut = true;
                        break;
                    }
                }
                Ok(())
            }
            LogicGoal::Not { goal, .. } => {
                let mut inner = Vec::new();
                let mut inner_cut = false;
                self.prove(goal, base, &mut inner, &mut inner_cut, depth + 1, None)?;
                if inner.is_empty() {
                    results.push(base.clone());
                }
                Ok(())
            }
            LogicGoal::Is { target, expr, span } => {
                let value = eval_arith(expr, base)
                    .map_err(|error| format!("{error} (строка {})", span.start))?;
                let mut subst = base.clone();
                if unify(target, &value, &mut subst) {
                    results.push(subst);
                }
                Ok(())
            }
        }
    }

    fn prove_sequence(
        &mut self,
        goals: &[LogicGoal],
        base: &Subst,
        results: &mut Vec<Subst>,
        cut: &mut bool,
        depth: usize,
        delta: Option<&DeltaContext>,
    ) -> Result<(), String> {
        let Some((first, rest)) = goals.split_first() else {
            results.push(base.clone());
            return Ok(());
        };
        let mut first_results = Vec::new();
        let mut first_cut = false;
        self.prove(
            first,
            base,
            &mut first_results,
            &mut first_cut,
            depth + 1,
            delta,
        )?;
        if first_cut {
            *cut = true;
        }
        for subst in first_results {
            let mut rest_cut = false;
            self.prove_sequence(rest, &subst, results, &mut rest_cut, depth + 1, delta)?;
            if rest_cut || first_cut {
                *cut = true;
                break;
            }
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn prove_atom(
        &mut self,
        name: &str,
        args: &[LogicTerm],
        span: pl_lexer::Span,
        base: &Subst,
        results: &mut Vec<Subst>,
        depth: usize,
        goal_ptr: usize,
        delta: Option<&DeltaContext>,
    ) -> Result<(), String> {
        let Some(relation) = self.relations.get(name) else {
            return Err(format!(
                "неизвестное отношение `{name}` (строка {})",
                span.start
            ));
        };
        if relation.arity != args.len() {
            return Err(format!(
                "отношение `{name}` ожидает {} аргументов, получено {} (строка {})",
                relation.arity,
                args.len(),
                span.start
            ));
        }
        if relation.tabled {
            let use_delta = delta.is_some_and(|context| {
                context.target == goal_ptr && context.stratum.contains(name)
            });
            let rows = if use_delta {
                delta
                    .and_then(|context| context.rows.get(name))
                    .cloned()
                    .unwrap_or_default()
            } else {
                self.tables.get(name).cloned().unwrap_or_default()
            };
            let call = self.calls;
            self.calls += 1;
            for row in rows {
                let row = freshen_terms(&row, call);
                let mut subst = base.clone();
                if row
                    .iter()
                    .zip(args.iter())
                    .all(|(row, arg)| unify(row, arg, &mut subst))
                {
                    results.push(subst);
                }
            }
            return Ok(());
        }

        let first_key = args
            .first()
            .map(|arg| resolve_term(arg, base))
            .filter(is_ground)
            .map(|term| term_key(&term));
        let mut candidates: Vec<usize> = if let Some(key) = &first_key {
            let mut candidates = relation.first_index.get(key).cloned().unwrap_or_default();
            for (index, clause) in relation.clauses.iter().enumerate() {
                let first_ground = clause.head.first().is_some_and(is_ground);
                if !first_ground && !candidates.contains(&index) {
                    candidates.push(index);
                }
            }
            candidates
        } else {
            (0..relation.clauses.len()).collect()
        };
        candidates.sort_unstable();
        candidates.dedup();

        for index in candidates {
            let clause = &relation.clauses[index];
            let (head, body) = rename_clause(&clause.head, &clause.body, self.steps);
            let mut subst = base.clone();
            if !head
                .iter()
                .zip(args.iter())
                .all(|(head, arg)| unify(head, arg, &mut subst))
            {
                continue;
            }
            let mut clause_cut = false;
            self.prove(&body, &subst, results, &mut clause_cut, depth + 1, None)?;
            if clause_cut {
                break;
            }
        }
        Ok(())
    }
}

fn rebuild_index(relation: &mut Relation) {
    relation.first_index.clear();
    for (index, clause) in relation.clauses.iter().enumerate() {
        let Some(first) = clause.head.first() else {
            continue;
        };
        if is_ground(first) {
            relation
                .first_index
                .entry(term_key(first))
                .or_default()
                .push(index);
        }
    }
}

fn canonicalize_terms(terms: &[LogicTerm]) -> Vec<LogicTerm> {
    let mut names = HashMap::new();
    let mut next = 0usize;
    terms
        .iter()
        .map(|term| canonical_term(term, &mut names, &mut next))
        .collect()
}

fn canonical_term(
    term: &LogicTerm,
    names: &mut HashMap<String, usize>,
    next: &mut usize,
) -> LogicTerm {
    let span = default_span();
    match term {
        LogicTerm::Var { name, .. } => {
            let index = *names.entry(name.clone()).or_insert_with(|| {
                let index = *next;
                *next += 1;
                index
            });
            LogicTerm::Var {
                name: format!("__t{index}"),
                query: false,
                span,
            }
        }
        LogicTerm::Atom { name, .. } => LogicTerm::Atom {
            name: name.clone(),
            span,
        },
        LogicTerm::Int { value, .. } => LogicTerm::Int {
            value: *value,
            span,
        },
        LogicTerm::Float { value, .. } => LogicTerm::Float {
            value: *value,
            span,
        },
        LogicTerm::Str { value, .. } => LogicTerm::Str {
            value: value.clone(),
            span,
        },
        LogicTerm::Bool { value, .. } => LogicTerm::Bool {
            value: *value,
            span,
        },
        LogicTerm::Unit { .. } => LogicTerm::Unit { span },
        LogicTerm::List { items, .. } => LogicTerm::List {
            items: items
                .iter()
                .map(|item| canonical_term(item, names, next))
                .collect(),
            span,
        },
        LogicTerm::Record { fields, .. } => LogicTerm::Record {
            fields: fields
                .iter()
                .map(|(name, value)| (name.clone(), canonical_term(value, names, next)))
                .collect(),
            span,
        },
    }
}

fn freshen_terms(terms: &[LogicTerm], call: usize) -> Vec<LogicTerm> {
    terms.iter().map(|term| freshen_term(term, call)).collect()
}

fn freshen_term(term: &LogicTerm, call: usize) -> LogicTerm {
    let span = default_span();
    match term {
        LogicTerm::Var { name, .. } => LogicTerm::Var {
            name: format!("__c{call}_{name}"),
            query: false,
            span,
        },
        LogicTerm::Atom { name, .. } => LogicTerm::Atom {
            name: name.clone(),
            span,
        },
        LogicTerm::Int { value, .. } => LogicTerm::Int {
            value: *value,
            span,
        },
        LogicTerm::Float { value, .. } => LogicTerm::Float {
            value: *value,
            span,
        },
        LogicTerm::Str { value, .. } => LogicTerm::Str {
            value: value.clone(),
            span,
        },
        LogicTerm::Bool { value, .. } => LogicTerm::Bool {
            value: *value,
            span,
        },
        LogicTerm::Unit { .. } => LogicTerm::Unit { span },
        LogicTerm::List { items, .. } => LogicTerm::List {
            items: items.iter().map(|item| freshen_term(item, call)).collect(),
            span,
        },
        LogicTerm::Record { fields, .. } => LogicTerm::Record {
            fields: fields
                .iter()
                .map(|(name, value)| (name.clone(), freshen_term(value, call)))
                .collect(),
            span,
        },
    }
}

fn compact_rows(rows: Vec<Vec<LogicTerm>>) -> Vec<Vec<LogicTerm>> {
    let mut kept: Vec<Vec<LogicTerm>> = Vec::new();
    for row in rows {
        if kept
            .iter()
            .any(|existing| existing == &row || row_subsumes(existing, &row))
        {
            continue;
        }
        kept.retain(|existing| !row_subsumes(&row, existing));
        kept.push(row);
    }
    kept
}

fn row_subsumes(general: &[LogicTerm], specific: &[LogicTerm]) -> bool {
    if general.len() != specific.len() {
        return false;
    }
    let mut bindings = HashMap::new();
    general
        .iter()
        .zip(specific.iter())
        .all(|(general, specific)| term_subsumes(general, specific, &mut bindings))
}

fn term_subsumes(
    general: &LogicTerm,
    specific: &LogicTerm,
    bindings: &mut HashMap<String, LogicTerm>,
) -> bool {
    match general {
        LogicTerm::Var { name, .. } => {
            if let Some(bound) = bindings.get(name) {
                return bound == specific;
            }
            bindings.insert(name.clone(), specific.clone());
            true
        }
        LogicTerm::List { items, .. } => match specific {
            LogicTerm::List {
                items: specific_items,
                ..
            } => {
                items.len() == specific_items.len()
                    && items
                        .iter()
                        .zip(specific_items.iter())
                        .all(|(general, specific)| term_subsumes(general, specific, bindings))
            }
            _ => false,
        },
        LogicTerm::Record { fields, .. } => match specific {
            LogicTerm::Record {
                fields: specific_fields,
                ..
            } => {
                fields.len() == specific_fields.len()
                    && fields.iter().all(|(name, general)| {
                        specific_fields
                            .iter()
                            .find(|(other, _)| other == name)
                            .is_some_and(|(_, specific)| term_subsumes(general, specific, bindings))
                    })
            }
            _ => false,
        },
        _ => general == specific,
    }
}

fn term_key(term: &LogicTerm) -> String {
    match term {
        LogicTerm::Var { .. } => "?".into(),
        LogicTerm::Atom { name, .. } => format!("a:{name}"),
        LogicTerm::Int { value, .. } => format!("i:{value}"),
        LogicTerm::Float { value, .. } => format!("f:{value}"),
        LogicTerm::Str { value, .. } => format!("s:{value}"),
        LogicTerm::Bool { value, .. } => format!("b:{value}"),
        LogicTerm::Unit { .. } => "u".into(),
        LogicTerm::List { items, .. } => format!(
            "[{}]",
            items.iter().map(term_key).collect::<Vec<_>>().join(",")
        ),
        LogicTerm::Record { fields, .. } => format!(
            "{{{}}}",
            fields
                .iter()
                .map(|(name, value)| format!("{}={}", name.name, term_key(value)))
                .collect::<Vec<_>>()
                .join(",")
        ),
    }
}

fn is_ground(term: &LogicTerm) -> bool {
    match term {
        LogicTerm::Var { .. } => false,
        LogicTerm::List { items, .. } => items.iter().all(is_ground),
        LogicTerm::Record { fields, .. } => fields.iter().all(|(_, value)| is_ground(value)),
        _ => true,
    }
}

fn eval_arith(expr: &Expr, subst: &Subst) -> Result<LogicTerm, String> {
    match expr {
        Expr::Int { value, .. } => Ok(LogicTerm::Int {
            value: *value,
            span: expr.span(),
        }),
        Expr::Float { value, .. } => Ok(LogicTerm::Float {
            value: *value,
            span: expr.span(),
        }),
        Expr::Ident(ident) => {
            let term = resolve_term(
                &LogicTerm::Var {
                    name: ident.name.clone(),
                    query: false,
                    span: ident.span,
                },
                subst,
            );
            if !is_ground(&term) {
                return Err(format!("`is`: переменная `{}` не связана", ident.name));
            }
            match term {
                LogicTerm::Int { .. } | LogicTerm::Float { .. } => Ok(term),
                other => Err(format!("`is`: ожидалось число, получено {other:?}")),
            }
        }
        Expr::Unary {
            op: UnOp::Neg,
            expr,
            ..
        } => {
            let value = eval_arith(expr, subst)?;
            match value {
                LogicTerm::Int { value, span } => Ok(LogicTerm::Int {
                    value: -value,
                    span,
                }),
                LogicTerm::Float { value, span } => Ok(LogicTerm::Float {
                    value: -value,
                    span,
                }),
                _ => Err("`is`: нельзя применить `-`".into()),
            }
        }
        Expr::Binary { op, lhs, rhs, span } => {
            let left = eval_arith(lhs, subst)?;
            let right = eval_arith(rhs, subst)?;
            let (a, b) = match (&left, &right) {
                (LogicTerm::Int { value: a, .. }, LogicTerm::Int { value: b, .. }) => {
                    (*a as f64, *b as f64)
                }
                (LogicTerm::Int { value: a, .. }, LogicTerm::Float { value: b, .. }) => {
                    (*a as f64, *b)
                }
                (LogicTerm::Float { value: a, .. }, LogicTerm::Int { value: b, .. }) => {
                    (*a, *b as f64)
                }
                (LogicTerm::Float { value: a, .. }, LogicTerm::Float { value: b, .. }) => (*a, *b),
                _ => return Err("`is`: арифметика требует числа".into()),
            };
            let float =
                matches!(left, LogicTerm::Float { .. }) || matches!(right, LogicTerm::Float { .. });
            let value = match op {
                pl_ast::BinOp::Add => a + b,
                pl_ast::BinOp::Sub => a - b,
                pl_ast::BinOp::Mul => a * b,
                pl_ast::BinOp::Div => {
                    if b == 0.0 {
                        return Err("`is`: деление на ноль".into());
                    }
                    a / b
                }
                pl_ast::BinOp::Mod => {
                    if b == 0.0 {
                        return Err("`is`: деление на ноль".into());
                    }
                    a % b
                }
                _ => return Err("`is`: неподдерживаемая операция".into()),
            };
            if float {
                Ok(LogicTerm::Float { value, span: *span })
            } else {
                Ok(LogicTerm::Int {
                    value: value as i64,
                    span: *span,
                })
            }
        }
        other => Err(format!("`is`: выражение {:?} не поддержано", other.span())),
    }
}

fn rename_clause(head: &[LogicTerm], body: &LogicGoal, id: usize) -> (Vec<LogicTerm>, LogicGoal) {
    let suffix = format!("#{id}");
    let head = head.iter().map(|term| rename_term(term, &suffix)).collect();
    let body = rename_goal(body, &suffix);
    (head, body)
}

fn rename_term(term: &LogicTerm, suffix: &str) -> LogicTerm {
    match term {
        LogicTerm::Var { name, query, span } => LogicTerm::Var {
            name: format!("{name}{suffix}"),
            query: *query,
            span: *span,
        },
        LogicTerm::List { items, span } => LogicTerm::List {
            items: items.iter().map(|item| rename_term(item, suffix)).collect(),
            span: *span,
        },
        LogicTerm::Record { fields, span } => LogicTerm::Record {
            fields: fields
                .iter()
                .map(|(name, value)| (name.clone(), rename_term(value, suffix)))
                .collect(),
            span: *span,
        },
        other => other.clone(),
    }
}

fn rename_goal(goal: &LogicGoal, suffix: &str) -> LogicGoal {
    match goal {
        LogicGoal::Atom { name, args, span } => LogicGoal::Atom {
            name: name.clone(),
            args: args.iter().map(|arg| rename_term(arg, suffix)).collect(),
            span: *span,
        },
        LogicGoal::And { goals, span } => LogicGoal::And {
            goals: goals.iter().map(|goal| rename_goal(goal, suffix)).collect(),
            span: *span,
        },
        LogicGoal::Or { goals, span } => LogicGoal::Or {
            goals: goals.iter().map(|goal| rename_goal(goal, suffix)).collect(),
            span: *span,
        },
        LogicGoal::Not { goal, span } => LogicGoal::Not {
            goal: Box::new(rename_goal(goal, suffix)),
            span: *span,
        },
        LogicGoal::Is { target, expr, span } => LogicGoal::Is {
            target: rename_term(target, suffix),
            expr: rename_expr(expr, suffix),
            span: *span,
        },
        other => other.clone(),
    }
}

fn rename_expr(expr: &Expr, suffix: &str) -> Box<Expr> {
    // Арифметика `is` использует лишь литералы и переменные; заменяем
    // идентификаторы на имена с суффиксом, не трогая структуру.
    let cloned = match expr {
        Expr::Ident(ident) => Expr::Ident(pl_ast::Ident::new(
            format!("{}{suffix}", ident.name),
            ident.span,
        )),
        Expr::Int { .. } | Expr::Float { .. } => expr.clone(),
        Expr::Unary {
            op,
            expr: inner,
            span,
        } => Expr::Unary {
            op: *op,
            expr: rename_expr(inner, suffix),
            span: *span,
        },
        Expr::Binary { op, lhs, rhs, span } => Expr::Binary {
            op: *op,
            lhs: rename_expr(lhs, suffix),
            rhs: rename_expr(rhs, suffix),
            span: *span,
        },
        other => other.clone(),
    };
    Box::new(cloned)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn var(name: &str) -> LogicTerm {
        LogicTerm::Var {
            name: name.into(),
            query: false,
            span: default_span(),
        }
    }

    fn int(value: i64) -> LogicTerm {
        LogicTerm::Int {
            value,
            span: default_span(),
        }
    }

    #[test]
    fn subsumption_prefers_general_answers() {
        assert!(row_subsumes(&[var("X")], &[int(1)]));
        assert!(!row_subsumes(&[int(1)], &[var("X")]));
        assert!(row_subsumes(&[var("X"), var("X")], &[int(1), int(1)]));
        assert!(!row_subsumes(&[var("X"), var("X")], &[int(1), int(2)]));
        let general_list = LogicTerm::List {
            items: vec![var("X")],
            span: default_span(),
        };
        let specific_list = LogicTerm::List {
            items: vec![int(1)],
            span: default_span(),
        };
        assert!(row_subsumes(&[general_list], &[specific_list]));
    }

    #[test]
    fn compaction_keeps_most_general_rows() {
        let rows = vec![vec![int(1)], vec![var("X")], vec![int(2)]];
        let compacted = compact_rows(rows);
        assert_eq!(compacted, vec![vec![var("X")]]);
    }

    #[test]
    fn add_rows_restrains_specific_answers() {
        let relations = HashMap::new();
        let mut solver = Solver::new(&relations);
        solver.tables.insert("q".into(), Vec::new());
        let clause = Clause {
            head: vec![var("X")],
            body: LogicGoal::True {
                span: default_span(),
            },
        };
        let mut specific = Subst::default();
        specific.bindings.insert("X".into(), int(1));
        assert!(!solver.add_rows("q", &clause, &[specific]).is_empty());
        let mut general = Subst::default();
        general.bindings.insert("X".into(), var("Y"));
        assert!(!solver.add_rows("q", &clause, &[general]).is_empty());
        let table = &solver.tables["q"];
        assert_eq!(table.len(), 1);
        assert!(row_subsumes(&table[0], &[int(1)]));
        assert!(!row_subsumes(&[int(1)], &table[0]));
    }
}
