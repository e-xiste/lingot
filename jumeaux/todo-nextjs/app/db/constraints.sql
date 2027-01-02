alter table users add primary key (id);
create unique index users_email on users (lower(email));

alter table sessions add primary key (token_hash);
create index sessions_user on sessions (user_id);
create index sessions_expires on sessions (expires_at);
alter table api_tokens add primary key (token_hash);
create index api_tokens_user on api_tokens (user_id);

alter table lists add primary key (id);

alter table members add primary key (id);
create unique index members_user_list on members (user_id, list_id) include (role);
create index members_list on members (list_id);

alter table tasks add primary key (id);
-- Page d'une liste sans filtre.
create index tasks_list_due on tasks (list_id, due, id);
-- Filtres ouvertes et terminées, compteurs du tableau de bord, page « aujourd'hui ».
create index tasks_list_done_due on tasks (list_id, done, due, id);

alter table tags add primary key (id);
create unique index tags_list_name on tags (list_id, name);

alter table task_tags add primary key (task_id, tag_id);
create index task_tags_tag on task_tags (tag_id, task_id);

alter table sessions add foreign key (user_id) references users on delete cascade;
alter table api_tokens add foreign key (user_id) references users on delete cascade;
alter table members add foreign key (user_id) references users on delete cascade;
alter table members add foreign key (list_id) references lists on delete cascade;
alter table tasks add foreign key (list_id) references lists on delete cascade;
alter table tags add foreign key (list_id) references lists on delete cascade;
alter table task_tags add foreign key (task_id) references tasks on delete cascade;
alter table task_tags add foreign key (tag_id) references tags on delete cascade;
