# Recipe: a write that touches many rows

An action is a single transaction: 50,000 rows in it would hold back the other writes for seconds. `in batches` ends an `insert ... select`, an `update` or a `delete` and splits it.

```lingot
action publish(body text) as
begin
  let post_id = insert into posts (author_id, body)
                values (session.user_id, :body) returning id;
  insert into feed (owner_id, post_id)
    select f.follower_id, :post_id from follows f
    where f.followee_id = session.user_id
    on conflict do nothing
    in batches;
  return :post_id as id;
end;
```

- The first 1,000 rows are written in the action. The rest follows after commit, in batches of 1,000 rows at most, between which the other writes go through; it resumes after a stop.
- The batches keep the parameters, the `let`s, `session.user_id` and the action's time, and judge the policy again at each batch (refused: stop, `forbidden`). They handle only the rows that existed at the action, read at the batch's time.
- Several `in batches` statements: one after the other. Deleting a row with many dependants (100,000 cascading deletions at most, otherwise `too_costly`): `delete from likes where post_id = :id in batches; delete from posts where id = :id in batches;` (each dependent table first), under a policy that checks `:id`.
- The query is scanned like a `page` view: no `limit`, aggregate or sort outside an index (E0902). An `update` does not change the column it scans (E0903). Into a table with a `unique`: `on conflict do nothing` (E0904). No `let n =` (E0901).
- A row refused after the response stops the job: the batches done stay. Tracking: `GET /_lingot/jobs`, stopping: `DELETE /_lingot/jobs/batches/{id}` (operator).
- 100 jobs waiting per account, 10,000 in all: `batches_backlog`.
- Changing the statement closes its jobs. During a `delete`, the rest is still visible.
