//! What a new organisation starts with.
use crate::{ctx::Tx, error::Result};

pub async fn org_defaults(tx: &mut Tx) -> Result<()> {
    sqlx::Executor::execute(&mut *tx.c, "
        insert into workspaces (name, icon) values ('Main workspace', 'layers');
        insert into pipelines (name, is_default) values ('Sales', true);
        insert into deal_stages (pipeline_id, name, color, probability, position, kind)
          select p.id, s.* from pipelines p, (values ('Lead','#8b8d98',10,1::float8,'open'),('Qualified','#0091ff',30,2,'open'),('Proposal','#8e4ec6',55,3,'open'),('Negotiation','#f5a524',75,4,'open'),('Won','#30a46c',100,5,'won'),('Lost','#e5484d',0,6,'lost')) s;
        insert into taxes (name, rate, is_default) values ('No tax', 0, true);
        insert into work_types (name, billable, color) values ('Delivery', true, '#5b5bd6'), ('Meetings', true, '#0091ff'), ('Internal', false, '#8b8d98');
        insert into job_roles (name, bill_rate, cost_rate, color) values ('Consultant', 120, 60, '#5b5bd6'), ('Designer', 110, 55, '#e93d82'), ('Developer', 130, 65, '#30a46c'), ('Project manager', 125, 62, '#f5a524');
        insert into ledger_accounts (code, name, kind) values ('4000', 'Services', 'income'), ('4100', 'Products', 'income'), ('5000', 'Subcontractors', 'cost'), ('5100', 'Travel', 'cost'), ('6000', 'Software', 'overhead');
        select privacy_seed();
        select starter_designs(cur_org());
        insert into people_profiles (user_id) values (cur_user());
    ").await?;
    crate::agreements::templates::seed(tx).await?;
    crate::insight::metrics::seed(tx).await
}
