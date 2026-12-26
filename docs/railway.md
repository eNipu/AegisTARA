# A test server on Railway

No shared test server runs today. The one described by decision D11
(project `aegistara-test`) no longer exists; its address does not answer.
This page says how to set one up again on the owner's Railway account, for
testing and demos. It is never a customer deployment.

For a test server on your own machine, use
`docker compose -f deploy/compose.test.yaml up --build` instead
(`docs/deployment.md`, "Test server").

## What to create

| Item | Value |
|---|---|
| Railway project | Any name, one environment |
| Services | `aegis-server` from this repository, and `Postgres` (Railway template) |
| Source | GitHub `eNipu/AegisTARA`, the branch to test. Every push builds and deploys |
| Build | `deploy/Dockerfile`, chosen by `railway.json` in the repository root |
| Health check | `GET /healthz` (set in `railway.json`) |
| Login | User name and password (`AEGIS_AUTH=password`) |

## Service variables

Set these on the `aegis-server` service. Keep the values in Railway only.

| Variable | Meaning |
|---|---|
| `AEGIS_AUTH` | `password` |
| `AEGIS_ADMIN_USERNAME` | The first administrator, created only when the user table is empty |
| `AEGIS_ADMIN_PASSWORD` | Its first password, a random value. Change it in the app after the first login |
| `AEGIS_SERVER_NAME` | Shown on the sign-in screen |
| `AEGIS_DATABASE_URL` | Reference to the `Postgres` service's private URL |
| `AEGIS_DB_TLS` | `off`: the database is on Railway's private network |
| `AEGIS_DEV_LICENSE` | `1`: no license file. Works only because of the next line |
| `CARGO_FEATURES` | `dev-license`, passed to the Docker build |
| `PORT` | `50051`, the port the server listens on and the domain targets |
| `RAILWAY_DOCKERFILE_PATH` | `deploy/Dockerfile` |
| `RUST_LOG` | Log filter |

Then generate a public domain for the service.

## Connect the desktop app

1. Start the app (`cargo run -p aegis-workbench --release`, or an installed build).
2. On the start screen, under **Company server**, enter the `https://` address
   of the domain. Leave **Connection** on `auto`: it picks gRPC-Web for
   `https://`, which Railway needs because its edge forwards HTTP/1.1 only.
3. Sign in as the admin user with the password from the variables.
4. Open the App settings (`⌘,` or Ctrl+,), **Administration**, change your
   password, and create users for the testers.

## Check it from a terminal

```sh
AEGIS_URL=https://<your domain> \
AEGIS_USER=admin AEGIS_PASSWORD='the password' \
  cargo run -p aegis-client --example smoke
```

It asks how to sign in, signs in over gRPC-Web, asks who you are, lists the
projects, signs out, and prints `ok`. The first failure prints its reason.

## Operate

- **Logs:** Railway dashboard, service `aegis-server`, Deployments, View logs.
  A good start shows `applied database migration`, `login: password` and
  `serving gRPC and gRPC-Web listen=0.0.0.0:50051`.
- **Reset the admin password:** sign in as another admin and set it in
  Administration. If no admin can sign in, empty the `aegis_user` table in the
  `Postgres` service (this removes every user and signs everyone out) and
  redeploy; the server then creates the admin again from the variables.
- **Wipe all data:** delete and recreate the `Postgres` service volume, then
  redeploy. Migrations run at start.
- **Turn it off:** delete the project, or remove the domain.

## Limits

- `dev-license` skips the license check, so there is no seat limit. Never
  use this image for a customer.
- All users share one address for the login limits, because
  `AEGIS_BEHIND_PROXY` is not set (docs/deployment.md). Fine for a test server.
- One replica only. The account cache assumes one server per database
  (ADR 0035).
- Proxies may close idle HTTP streams. The server sends a heartbeat on `Watch`
  every 20 s and the app restarts a stream that is silent for 60 s
  (ADR 0036).
