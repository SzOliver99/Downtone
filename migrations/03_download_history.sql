CREATE TABLE IF NOT EXISTS download_history (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    url TEXT NOT NULL UNIQUE,
    title TEXT NOT NULL,
    uploader TEXT,
    thumbnail TEXT,
    media_kind TEXT NOT NULL DEFAULT 'audio',
    format TEXT NOT NULL DEFAULT 'mp3',
    quality TEXT NOT NULL DEFAULT 'best',
    duration_secs INTEGER,
    file_size_bytes INTEGER,
    output_path TEXT NOT NULL DEFAULT '',
    downloaded_at TEXT NOT NULL DEFAULT (datetime('now'))
);
