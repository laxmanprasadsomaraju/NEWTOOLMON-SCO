-- Which row of which request made an agreement, so that a request sent twice sends nothing twice.
alter table agreements add column request_key text;
create unique index agreements_request on agreements (org_id, request_key) where request_key is not null;
