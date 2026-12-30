//! LIB-030/031/050/051: measure elapsed study independently of check-in.
use crate::{m5, AppService, AppServiceError};
use el_storage::Storage;
use rusqlite::params;
use std::time::Instant;

#[derive(Default)]
pub(crate) struct Timer {
    origin: Option<Instant>,
    last: i64,
    until: i64,
    playing: bool,
    activity: Option<&'static str>,
    workspace: Option<String>,
}

impl Timer {
    fn sample(
        &mut self,
        now: i64,
        playing: bool,
        input: Option<&'static str>,
        workspace: Option<&str>,
    ) -> (i64, &'static str) {
        let elapsed = now - self.last;
        let same = self.workspace.as_deref() == workspace;
        let end = if self.playing {
            now
        } else {
            now.min(self.until)
        };
        // Never bill a suspended machine or a gap during a workspace switch.
        let active = if same && elapsed <= 10_000 {
            (end - self.last).max(0)
        } else {
            0
        };
        let kind = self
            .activity
            .filter(|_| self.until > self.last)
            .unwrap_or("listen");
        if !same {
            self.workspace = workspace.map(str::to_owned);
            self.until = 0;
        }
        if input.is_some() {
            self.until = now + 120_000;
            self.activity = input;
        }
        self.last = now;
        self.playing = playing;
        (active, kind)
    }
}

fn day_at(db: &Storage, local: &str) -> Result<(String, i64), AppServiceError> {
    Ok(db.conn().query_row(
        "SELECT date(?1,'-4 hours'),
        CAST(strftime('%H',?1,'-4 hours') AS INTEGER)*3600000+
        CAST(strftime('%M',?1) AS INTEGER)*60000+
        CAST(round(strftime('%f',?1)*1000) AS INTEGER)",
        [local],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?)
}

fn local_time(db: &Storage) -> Result<String, AppServiceError> {
    Ok(db.conn().query_row(
        "SELECT strftime('%Y-%m-%d %H:%M:%f','now','localtime')",
        [],
        |r| r.get(0),
    )?)
}

pub(crate) fn credit(
    db: &Storage,
    day: &str,
    workspace: Option<&str>,
    kind: &str,
    ms: i64,
) -> Result<(), AppServiceError> {
    if ms <= 0 {
        return Ok(());
    }
    let key = format!("daily:{day}:{}:{kind}", workspace.unwrap_or_default());
    db.conn().execute("INSERT INTO study_log(id,date,workspace_id,activity,active_ms)
        VALUES(?1,?2,?3,?4,?5) ON CONFLICT(id) DO UPDATE SET active_ms=active_ms+excluded.active_ms",
        params![key,day,workspace,kind,ms])?;
    Ok(())
}

/// LIB-031 / PLY-009. Media with actual study time.
pub struct RecentLesson {
    /// Location of the source file.
    pub path: String,
    /// Identity of the current media.
    pub quick_hash: String,
    /// Saved playback position.
    pub position_ms: i64,
    /// Media length.
    pub duration_ms: i64,
}

/// Daily dashboard, excluding any artificial time for check-ins.
pub struct Dashboard {
    /// Overall statistics.
    pub stats: m5::StudyStats,
    /// Active time today.
    pub today_ms: i64,
    /// Active time since Monday.
    pub week_ms: i64,
    /// Configured daily target.
    pub goal_ms: u32,
    /// Current consecutive check-ins.
    pub streak: u32,
    /// Last seven local study dates with check-in flags and active milliseconds.
    pub days: Vec<(String, bool, i64)>,
    /// Recently opened files with study history.
    pub recent: Vec<RecentLesson>,
    /// Today's activity distribution.
    pub activities: Vec<(String, i64)>,
}

fn summary(
    db: &Storage,
    day: &str,
    minutes: Option<u32>,
    check: bool,
) -> Result<Dashboard, AppServiceError> {
    let mut settings = db.get_settings()?;
    if let Some(value @ 1..=1440) = minutes {
        settings.general.daily_goal_ms = value * 60_000;
        db.set_settings(&settings)?;
    }
    let goal_ms = settings.general.daily_goal_ms;
    let conn = db.conn();
    let mut stmt=conn.prepare("SELECT activity,SUM(active_ms) FROM study_log WHERE date=?1 GROUP BY activity ORDER BY 2 DESC")?;
    let activities = stmt
        .query_map([day], |r| Ok((r.get(0)?, r.get::<_, i64>(1)?)))?
        .collect::<Result<Vec<_>, _>>()?;
    let today_ms = activities.iter().map(|(_, ms)| *ms).sum::<i64>();
    if check && today_ms >= i64::from(goal_ms) {
        let snapshot = serde_json::json!({"goalMs":goal_ms}).to_string();
        conn.execute("INSERT INTO checkin(date,goal_json,done_at) VALUES(?1,?2,unixepoch())
            ON CONFLICT(date) DO UPDATE SET goal_json=excluded.goal_json,done_at=excluded.done_at WHERE checkin.done_at IS NULL",
            params![day,snapshot])?;
    }
    // TODO(Q-015): Monday starts the week. Yesterday's streak remains live until 04:00.
    let week_ms = conn.query_row(
        "SELECT COALESCE(SUM(active_ms),0) FROM study_log
        WHERE date BETWEEN date(?1,'-6 days','weekday 1') AND ?1",
        [day],
        |r| r.get(0),
    )?;
    let streak = conn.query_row(
        "WITH ranked AS (
        SELECT julianday(?1)-julianday(date) AS age, row_number() OVER(ORDER BY date DESC)-1 AS n
        FROM checkin WHERE done_at IS NOT NULL AND date<=?1)
        SELECT count(*) FROM ranked WHERE age-n=(SELECT min(age) FROM ranked) AND age-n<=1",
        [day],
        |r| r.get(0),
    )?;
    let mut dates = conn.prepare(
        "WITH RECURSIVE days(d) AS (SELECT date(?1,'-6 days') UNION ALL
        SELECT date(d,'+1 day') FROM days WHERE d<?1)
        SELECT d,done_at IS NOT NULL,
        COALESCE((SELECT SUM(active_ms) FROM study_log WHERE date=d),0)
        FROM days LEFT JOIN checkin ON date=d ORDER BY d",
    )?;
    let days = dates
        .query_map([day], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<Result<Vec<_>, _>>()?;
    let mut files = conn.prepare(
        "SELECT m.path,m.quick_hash,max(0,min(COALESCE(p.pos_ms,0),m.duration_ms)),m.duration_ms
        FROM media_file m JOIN workspace w ON w.id=(
            SELECT x.id FROM workspace x WHERE x.media_id=m.id AND x.id IN(
                SELECT workspace_id FROM study_log WHERE active_ms>0
            ) ORDER BY x.updated_at DESC,x.id LIMIT 1)
        LEFT JOIN playback_state p ON p.workspace_id=w.id
        ORDER BY m.last_opened_at DESC,m.rowid DESC LIMIT 3",
    )?;
    let recent = files
        .query_map([], |r| {
            Ok(RecentLesson {
                path: r.get(0)?,
                quick_hash: r.get(1)?,
                position_ms: r.get(2)?,
                duration_ms: r.get(3)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Dashboard {
        recent,
        stats: m5::get_study_stats(db, day)?,
        today_ms,
        week_ms,
        goal_ms,
        streak,
        days,
        activities,
    })
}

impl AppService {
    /// Sample transport and recent learning interaction. No client duration is accepted.
    ///
    /// # Errors
    /// Returns database errors on time attribution or write failure.
    pub fn study_tick(&mut self, action: Option<&str>) -> Result<(), AppServiceError> {
        let workspace = self.session.as_ref().map(|s| s.workspace_id.as_str());
        let playing = self
            .session
            .as_ref()
            .and_then(|s| s.output.as_ref())
            .is_some_and(|out| {
                out.telemetry
                    .is_playing
                    .load(std::sync::atomic::Ordering::Relaxed)
            });
        let input = match action {
            _ if self.recorder.is_some() => Some("speaking"),
            Some("vocab") => Some("vocab"),
            _ if workspace.is_none() => None,
            Some("speaking") => Some("speaking"),
            Some("listen") => Some("listen"),
            Some("dictation") => Some("dictation"),
            Some("sentence") => Some("sentence"),
            _ => None,
        };
        let now = self
            .study_timer
            .origin
            .get_or_insert_with(Instant::now)
            .elapsed()
            .as_millis();
        let (ms, kind) = self.study_timer.sample(
            i64::try_from(now).unwrap_or(i64::MAX),
            playing,
            input,
            workspace,
        );
        if ms == 0 {
            return Ok(());
        }
        let db = &self.storage;
        let (day, since) = day_at(db, &local_time(db)?)?;
        if since < ms {
            let yesterday: String =
                db.conn()
                    .query_row("SELECT date(?1,'-1 day')", [&day], |r| r.get(0))?;
            credit(db, &yesterday, workspace, kind, ms - since)?;
        }
        credit(db, &day, workspace, kind, ms.min(since))
    }

    /// Read progress, optionally changing the goal or claiming a completed day.
    ///
    /// # Errors
    /// Propagates storage and settings errors.
    pub fn study_dashboard(
        &self,
        minutes: Option<u32>,
        check: bool,
    ) -> Result<Dashboard, AppServiceError> {
        let db = &self.storage;
        summary(db, &day_at(db, &local_time(db)?)?.0, minutes, check)
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lib_030_clock_counts_vocabulary_without_media() -> Result<(), AppServiceError> {
        let mut svc = AppService::new_in_memory("unused")?;
        svc.study_tick(Some("vocab"))?;
        let origin = svc
            .study_timer
            .origin
            .ok_or(AppServiceError::NoActiveSession)?;
        svc.study_timer.origin = origin.checked_sub(std::time::Duration::from_secs(2));
        svc.study_tick(None)?;
        let progress = svc.study_dashboard(None, true)?;
        assert!(!progress.stats.checked_in_today);
        assert!(progress.stats.total_active_ms >= 2000);
        assert_eq!(progress.goal_ms, 1_800_000);
        Ok(())
    }

    #[test]
    fn at_lib_004_ten_minutes_plus_at_most_two_idle() {
        let mut timer = Timer::default();
        let mut total = 0;
        for sec in 0..=900 {
            total += timer
                .sample(
                    sec * 1000,
                    sec < 600,
                    (sec == 600).then_some("listen"),
                    Some("ws"),
                )
                .0;
        }
        assert_eq!(total, 720_000);
        assert_eq!(
            timer
                .sample(901_000, false, Some("dictation"), Some("ws"))
                .0,
            0
        );
        assert_eq!(timer.sample(902_000, false, None, Some("other")).0, 0);
        assert_eq!(timer.sample(903_000, false, None, Some("other")).0, 0);
    }

    #[test]
    fn lib_050_checkin_never_creates_time_or_rewrites_snapshot() -> Result<(), AppServiceError> {
        let storage = Storage::open_in_memory()?;
        let day = "2026-12-30";
        assert!(
            !summary(&storage, day, Some(1), true)?
                .stats
                .checked_in_today
        );
        credit(&storage, day, None, "vocab", 59_999)?;
        assert!(!summary(&storage, day, None, true)?.stats.checked_in_today);
        credit(&storage, day, None, "vocab", 1)?;
        let done = summary(&storage, day, None, true)?;
        assert!(done.stats.checked_in_today);
        assert_eq!(done.streak, 1);
        assert_eq!(done.today_ms, 60_000);
        let again = summary(&storage, day, Some(10), true)?;
        assert_eq!(again.stats.total_active_ms, 60_000);
        assert_eq!(again.stats.checkin_days, 1);
        let json: String = storage
            .conn()
            .query_row("SELECT goal_json FROM checkin", [], |r| r.get(0))?;
        assert_eq!(json, r#"{"goalMs":60000}"#);
        Ok(())
    }

    #[test]
    fn lib_051_local_cutoff_week_and_streak_gap() -> Result<(), AppServiceError> {
        let db = Storage::open_in_memory()?;
        assert_eq!(day_at(&db, "2026-12-28 03:59:59")?.0, "2026-12-27");
        assert_eq!(
            day_at(&db, "2026-12-28 04:00:00")?,
            ("2026-12-28".into(), 0)
        );
        for day in ["2026-12-25", "2026-12-27", "2026-12-28"] {
            credit(&db, day, None, "listen", 60_000)?;
            summary(&db, day, Some(1), true)?;
        }
        let next = summary(&db, "2026-12-29", None, false)?;
        assert_eq!((next.today_ms, next.week_ms, next.streak), (0, 60000, 2));
        assert_eq!(
            next.days.iter().map(|d| d.2).collect::<Vec<_>>(),
            [0, 0, 60000, 0, 60000, 60000, 0]
        );
        assert_eq!(summary(&db, "2026-12-30", None, false)?.streak, 0);
        Ok(())
    }

    #[test]
    fn lib_031_recent_lesson_and_daily_totals() -> Result<(), AppServiceError> {
        let db = Storage::open_in_memory()?;
        let day = "2026-12-31";
        db.conn().execute_batch(
            "INSERT INTO media_file VALUES('m','abc','lesson.wav',1,3000,'audio',1);
        INSERT INTO workspace VALUES('w','m',NULL,'lesson','en',1);
        INSERT INTO playback_state(workspace_id,pos_ms,repeat_mode) VALUES('w',1200,'marked');",
        )?;
        assert!(summary(&db, day, None, false)?.recent.is_empty());
        credit(&db, day, Some("w"), "listen", 1000)?;
        credit(&db, day, Some("w"), "speaking", 900)?;
        let data = summary(&db, day, None, false)?;
        assert_eq!(data.recent.len(), 1);
        assert_eq!(data.recent[0].position_ms, 1200);
        assert_eq!(data.days[6].2, 1900);
        Ok(())
    }
}
