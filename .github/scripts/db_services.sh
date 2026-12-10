#!/usr/bin/env bash
# Starts the database servers that tests/check_databases.py runs its live tests against (issue #269,
# spec/databases.md), waits until each answers, and prints the variables that point the tests at them. Linux only:
# it needs Docker. Usage: bash .github/scripts/db_services.sh >> "$GITHUB_ENV"
set -euo pipefail

log() { echo "$*" >&2; }

# PostgreSQL with TLS on, from a throwaway self-signed certificate (the live test asks for TLS).
certs="$(mktemp -d)"
openssl req -x509 -newkey rsa:2048 -nodes -days 2 -subj "/CN=localhost" \
  -keyout "$certs/server.key" -out "$certs/server.crt" >/dev/null 2>&1
chmod 644 "$certs/server.key" "$certs/server.crt"
docker run -d --name bd-pg -p 15432:5432 -e POSTGRES_PASSWORD=secret -e POSTGRES_DB=burdin -v "$certs:/certs:ro" \
  --entrypoint sh postgres:17-alpine -c \
  'cp /certs/server.* /tmp/ && chown postgres /tmp/server.* && chmod 600 /tmp/server.key && exec docker-entrypoint.sh postgres -c ssl=on -c ssl_cert_file=/tmp/server.crt -c ssl_key_file=/tmp/server.key' >&2
docker run -d --name bd-mysql -p 13306:3306 -e MYSQL_ROOT_PASSWORD=secret -e MYSQL_DATABASE=burdin mysql:8.4 >&2
docker run -d --name bd-redis -p 16379:6379 redis:7-alpine --requirepass secret >&2
docker run -d --name bd-mongo -p 27018:27017 -e MONGO_INITDB_ROOT_USERNAME=root -e MONGO_INITDB_ROOT_PASSWORD=secret \
  mongo:8 >&2
docker run -d --name bd-mssql -p 11433:1433 -e ACCEPT_EULA=Y -e 'MSSQL_SA_PASSWORD=Burdin#Secret1' \
  mcr.microsoft.com/mssql/server:2022-latest >&2

wait_for() {
  local name="$1"
  shift
  for _ in $(seq 1 120); do
    if "$@" >/dev/null 2>&1; then
      log "$name is up"
      return 0
    fi
    sleep 2
  done
  log "$name did not start"
  docker logs "$name" 2>&1 | tail -40 >&2
  return 1
}

wait_for bd-pg docker exec bd-pg pg_isready -U postgres -d burdin
wait_for bd-mysql docker exec bd-mysql mysql -uroot -psecret -e 'SELECT 1' burdin
wait_for bd-redis docker exec bd-redis redis-cli -a secret ping
wait_for bd-mongo docker exec bd-mongo mongosh --quiet -u root -p secret --eval 'db.runCommand({ping: 1})'
wait_for bd-mssql docker exec bd-mssql /opt/mssql-tools18/bin/sqlcmd -C -S localhost -U sa -P 'Burdin#Secret1' -Q 'SELECT 1'

echo "BURDIN_TEST_POSTGRES=postgres://postgres:secret@127.0.0.1:15432/burdin"
echo "BURDIN_TEST_MYSQL=mysql://root:secret@127.0.0.1:13306/burdin"
echo "BURDIN_TEST_REDIS=redis://:secret@127.0.0.1:16379"
echo "BURDIN_TEST_MONGODB=mongodb://root:secret@127.0.0.1:27018/?authSource=admin"
echo "BURDIN_TEST_MSSQL=sqlserver://sa:Burdin%23Secret1@127.0.0.1:11433/master"
echo "BURDIN_REQUIRE_LIVE=1"
