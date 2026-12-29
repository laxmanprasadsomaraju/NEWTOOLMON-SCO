//! Scheduled business work: overdue documents, retainers and recurring documents.
use super::{payments, recurring, retainers};
use crate::{ctx::{App, Tx, Who}, error::{Error, Result}};
use uuid::Uuid;

#[derive(Debug, Default, PartialEq)] pub struct Done { pub overdue: usize, pub retainer_invoices: usize, pub documents: usize }

pub async fn run(app: App) {
    loop {
        if let Err(e) = run_due(&app).await { tracing::error!(error = ?e, "business jobs failed"); }
        if let Err(e) = crate::insight::saved::run_due(&app).await { tracing::error!(error = ?e, "sending reports failed"); }
        if let Err(e) = crate::insight::schedules::run_due(&app).await { tracing::error!(error = ?e, "sending dashboards failed"); }
        if let Err(e) = super::reminders::run_due(&app).await { tracing::error!(error = ?e, "reminders for time failed"); }
        if let Err(e) = super::caps::warn_due(&app).await { tracing::error!(error = ?e, "checking maximums failed"); }
        if let Err(e) = super::approval::run_due(&app).await { tracing::error!(error = ?e, "approvals failed"); }
        if let Err(e) = super::orders::warn_due(&app).await { tracing::error!(error = ?e, "checking clients' orders failed"); }
        if let Err(e) = super::holidays::upkeep(&app).await { tracing::error!(error = ?e, "holiday calendars failed"); }
        if let Err(e) = super::meetings::remind_due(&app).await { tracing::error!(error = ?e, "reminders for meetings failed"); }
        if let Err(e) = super::rates::upkeep(&app).await { tracing::error!(error = ?e, "prices of people failed"); }
        if let Err(e) = super::utilisation::upkeep(&app).await { tracing::error!(error = ?e, "targets failed"); }
        if let Err(e) = super::cover::run_due(&app).await { tracing::error!(error = ?e, "cover failed"); }
        if let Err(e) = super::onboarding::run_due(&app).await { tracing::error!(error = ?e, "onboarding failed"); }
        if let Err(e) = super::feeds::run_due(&app).await { tracing::error!(error = ?e, "connected calendars failed"); }
        if let Err(e) = super::scores::run_due(&app).await { tracing::error!(error = ?e, "scores failed"); }
        if let Err(e) = crate::mailbox::series::run_due(&app).await { tracing::error!(error = ?e, "email series failed"); }
        tokio::time::sleep(std::time::Duration::from_secs(60)).await;
    }
}

/// Does everything that is due now. Each piece is its own transaction that claims its row, so several servers can run this
/// at once and one failure doesn't hold up the rest. Candidates may be a day early; each job checks the organisation's own date.
pub async fn run_due(app: &App) -> Result<Done> {
    let mut done = Done::default();
    let mut all = Tx::all_orgs(&app.pool).await?;
    let orgs: Vec<Uuid> = sqlx::query_scalar("select distinct org_id from documents where deleted_at is null and balance > 0 and due_date <= current_date + 1 and status in ('sent','viewed','partially_paid','received')").fetch_all(&mut *all).await?;
    let retainers: Vec<(Uuid, Uuid)> = sqlx::query_as("select org_id, id from retainers where active and deleted_at is null and start_date <= current_date + 1").fetch_all(&mut *all).await?;
    let rules: Vec<(Uuid, Uuid)> = sqlx::query_as("select org_id, id from recurring_rules where kind = 'document' and active and deleted_at is null and next_run <= current_date + 1 and not org_held(org_id) order by next_run").fetch_all(&mut *all).await?;
    drop(all);
    let begin = async |org: Uuid| Tx::begin(&app.pool, Who::system(org, "system")).await;
    for org in orgs {
        let r = async { let mut tx = begin(org).await?; let n = payments::mark_overdue(&mut tx).await?; tx.commit().await?; Ok::<_, Error>(n) }.await;
        match r { Ok(n) => done.overdue += n, Err(e) => tracing::error!(%org, error = ?e, "marking overdue documents failed") }
    }
    for (org, id) in retainers {
        let r = async { let mut tx = begin(org).await?; let d = retainers::upkeep(&mut tx, id).await?; tx.commit().await?; Ok::<_, Error>(d) }.await;
        match r { Ok(d) => done.retainer_invoices += d.is_some() as usize, Err(e) => tracing::error!(%org, retainer = %id, error = ?e, "retainer upkeep failed") }
    }
    for (org, id) in rules {
        // Catches up after downtime, but never floods.
        for _ in 0..60 {
            let r = async { let mut tx = begin(org).await?; let d = recurring::run(&mut tx, id).await?; tx.commit().await?; Ok::<_, Error>(d) }.await;
            match r {
                Ok(Some(_)) => done.documents += 1,
                Ok(None) => break,
                Err(e) => {
                    let (status, _, message, _) = e.parts();
                    if status.is_server_error() || status == axum::http::StatusCode::CONFLICT { tracing::error!(%org, rule = %id, error = ?e, "recurring document failed"); }
                    else { let mut tx = begin(org).await?; recurring::pause(&mut tx, id, &message).await?; tx.commit().await?; }
                    break;
                }
            }
        }
    }
    Ok(done)
}
