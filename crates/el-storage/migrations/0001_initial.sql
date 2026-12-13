-- 0001_initial.sql: Initial EchoLoop user.db schema (DATA-MODEL §4)

CREATE TABLE IF NOT EXISTS media_file (
    id TEXT PRIMARY KEY,
    quick_hash TEXT NOT NULL UNIQUE,
    path TEXT NOT NULL,
    size INTEGER NOT NULL,
    duration_ms INTEGER NOT NULL,
    kind TEXT NOT NULL,
    last_opened_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS workspace (
    id TEXT PRIMARY KEY,
    media_id TEXT NOT NULL REFERENCES media_file(id) ON DELETE CASCADE,
    courseware_path TEXT,
    title TEXT NOT NULL,
    language TEXT NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_workspace_media_id ON workspace(media_id);

CREATE TABLE IF NOT EXISTS segment (
    id TEXT PRIMARY KEY,
    workspace_id TEXT NOT NULL REFERENCES workspace(id) ON DELETE CASCADE,
    idx INTEGER NOT NULL,
    start_ms INTEGER NOT NULL,
    end_ms INTEGER NOT NULL,
    text TEXT NOT NULL DEFAULT '',
    translation TEXT,
    note TEXT,
    speaker TEXT,
    selected INTEGER NOT NULL DEFAULT 1,
    check_text INTEGER NOT NULL DEFAULT 0,
    needs_text INTEGER NOT NULL DEFAULT 0
);

CREATE INDEX IF NOT EXISTS idx_segment_workspace_idx ON segment(workspace_id, idx);

CREATE TABLE IF NOT EXISTS word_timing (
    segment_id TEXT NOT NULL REFERENCES segment(id) ON DELETE CASCADE,
    token_index INTEGER NOT NULL,
    start_ms INTEGER NOT NULL,
    end_ms INTEGER NOT NULL,
    source TEXT NOT NULL,
    PRIMARY KEY (segment_id, token_index)
);

CREATE TABLE IF NOT EXISTS segment_edit_log (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    workspace_id TEXT NOT NULL REFERENCES workspace(id) ON DELETE CASCADE,
    op_json TEXT NOT NULL,
    created_at INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_segment_edit_log_ws ON segment_edit_log(workspace_id, id);

CREATE TABLE IF NOT EXISTS repeat_plan (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    builtin INTEGER NOT NULL DEFAULT 0,
    passes_json TEXT NOT NULL,
    loops INTEGER NOT NULL DEFAULT 1
);

CREATE TABLE IF NOT EXISTS bookmark (
    workspace_id TEXT NOT NULL REFERENCES workspace(id) ON DELETE CASCADE,
    slot INTEGER NOT NULL CHECK (slot >= 0 AND slot <= 9),
    from_ms INTEGER NOT NULL,
    to_ms INTEGER,
    PRIMARY KEY (workspace_id, slot)
);

CREATE TABLE IF NOT EXISTS playback_state (
    workspace_id TEXT PRIMARY KEY REFERENCES workspace(id) ON DELETE CASCADE,
    pos_ms INTEGER NOT NULL DEFAULT 0,
    segment_id TEXT,
    repeat_mode TEXT NOT NULL,
    rate REAL NOT NULL DEFAULT 1.0,
    volume REAL NOT NULL DEFAULT 1.0
);

CREATE TABLE IF NOT EXISTS dictation_session (
    id TEXT PRIMARY KEY,
    workspace_id TEXT NOT NULL REFERENCES workspace(id) ON DELETE CASCADE,
    mode TEXT NOT NULL,
    settings_json TEXT NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('in_progress', 'completed')),
    started_at INTEGER NOT NULL,
    finished_at INTEGER,
    report_json TEXT
);

CREATE INDEX IF NOT EXISTS idx_dictation_session_ws ON dictation_session(workspace_id, status);

CREATE TABLE IF NOT EXISTS dictation_item (
    session_id TEXT NOT NULL REFERENCES dictation_session(id) ON DELETE CASCADE,
    segment_id TEXT NOT NULL,
    input TEXT NOT NULL,
    result_json TEXT NOT NULL,
    hints_json TEXT NOT NULL,
    attempts INTEGER NOT NULL DEFAULT 1,
    elapsed_ms INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (session_id, segment_id)
);

CREATE TABLE IF NOT EXISTS recording (
    id TEXT PRIMARY KEY,
    workspace_id TEXT NOT NULL REFERENCES workspace(id) ON DELETE CASCADE,
    segment_id TEXT NOT NULL,
    path TEXT NOT NULL,
    duration_ms INTEGER NOT NULL,
    created_at INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_recording_ws_seg ON recording(workspace_id, segment_id);

CREATE TABLE IF NOT EXISTS speaking_score (
    recording_id TEXT PRIMARY KEY REFERENCES recording(id) ON DELETE CASCADE,
    engine TEXT NOT NULL,
    overall REAL NOT NULL,
    pron REAL NOT NULL,
    intonation REAL NOT NULL,
    fluency REAL NOT NULL,
    volume REAL NOT NULL,
    completeness REAL NOT NULL,
    detail_json TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS hard_sentence (
    id TEXT PRIMARY KEY,
    workspace_id TEXT NOT NULL REFERENCES workspace(id) ON DELETE CASCADE,
    segment_id TEXT NOT NULL,
    snapshot_text TEXT NOT NULL,
    source TEXT NOT NULL CHECK (source IN ('manual', 'dictation', 'speaking')),
    created_at INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_hard_sentence_ws ON hard_sentence(workspace_id);

CREATE TABLE IF NOT EXISTS vocab_entry (
    id TEXT PRIMARY KEY,
    word TEXT NOT NULL,
    lemma TEXT NOT NULL,
    level INTEGER NOT NULL CHECK (level >= 1 AND level <= 5),
    context_json TEXT NOT NULL,
    added_at INTEGER NOT NULL,
    review_json TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_vocab_entry_word ON vocab_entry(word);

CREATE TABLE IF NOT EXISTS study_log (
    id TEXT PRIMARY KEY,
    date TEXT NOT NULL,
    workspace_id TEXT REFERENCES workspace(id) ON DELETE SET NULL,
    activity TEXT NOT NULL,
    active_ms INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_study_log_date ON study_log(date);

CREATE TABLE IF NOT EXISTS checkin (
    date TEXT PRIMARY KEY,
    goal_json TEXT NOT NULL,
    done_at INTEGER
);

CREATE TABLE IF NOT EXISTS playlist_item (
    id TEXT PRIMARY KEY,
    kind TEXT NOT NULL CHECK (kind IN ('courseware', 'media', 'folder')),
    path TEXT NOT NULL,
    parent_id TEXT,
    sort_key TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS setting (
    key TEXT PRIMARY KEY,
    value_json TEXT NOT NULL
);
