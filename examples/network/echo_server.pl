# M6-polish: минимальный TCP echo-сервер.
# Запуск: pl run examples/network/echo_server.pl
# Клиент: nc 127.0.0.1 45678
fn main() {
  let listener = tcp_listen("127.0.0.1:45678")
  let client = tcp_accept(listener)
  let line = tcp_read_line(client)
  tcp_write(client, line)
  tcp_close(client)
  tcp_close(listener)
}
