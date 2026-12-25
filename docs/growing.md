# Growing

What to do when more people use the server, and what was measured.

## Add copies of the server

Servers keep nothing important in memory, so add copies freely:

```
docker compose up -d --scale server=3
```

An automatic test runs two servers on one database and checks that updates reach people on the other one.

| When this is the limit | Do this |
|---|---|
| Server processor | More copies |
| Database connections | Lower `DB_CONNECTIONS`, or add PgBouncer. Live updates use `LISTEN`, so each server's connection for that must go straight to PostgreSQL |
| Database processor or disk | A larger database computer first |
| Stored file contents | They are in PostgreSQL today. Moving them to object storage such as S3 is the first change to make for very large use |

## Measured speed

`npm run load`, with 100,000 people in 20,000 teams in the database. One server, PostgreSQL and all callers shared one laptop (Intel i5-1235U, 16 GB), so a real server has more to give.

| What | Callers at once | Per second | Middle | 95 of 100 within |
|---|---|---|---|---|
| Who am I, and my projects | 64 | 1,018 | 52 ms | 108 ms |
| Project overview | 64 | 564 | 106 ms | 226 ms |
| Search files, code, notes, requests | 64 | 723 | 88 ms | 121 ms |
| Project map, 40 files | 64 | 590 | 108 ms | 159 ms |
| Project map, 5,000 files | 8 | 39 | 216 ms | 262 ms |
| Search in 5,000 files | 8 | 202 | 39 ms | 49 ms |

2,000 people connected live in 1.5 seconds. A change reached a team of five in 4.8 ms (middle).

This shows that 100,000 accounts do not slow it down. It does not show 100,000 people working at the same moment, which nobody has tested.
