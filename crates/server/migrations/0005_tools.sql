-- Imports are analysed first and run later, so parsed rows wait here between the two. Credentials never do.
alter table import_jobs add column kind text not null default 'file', add column tables jsonb not null default '[]', add column people jsonb not null default '[]';
alter table import_jobs drop constraint import_jobs_status_check;
alter table import_jobs add constraint import_jobs_status_check check (status in ('analyzing','draft','running','done','failed','rolled_back'));
create table import_rows (org_id uuid not null default cur_org() references orgs on delete cascade, job_id uuid not null references import_jobs on delete cascade,
  table_no int not null, row_no int not null, data jsonb not null, primary key (job_id, table_no, row_no)); select secure('import_rows');
create index on external_ids (job_id);
