CREATE TABLE IF NOT EXISTS url_buffer (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    url TEXT NOT NULL UNIQUE,
    status TEXT NOT NULL DEFAULT 'queued',
    error TEXT,
    media_kind TEXT NOT NULL DEFAULT 'audio',
    format TEXT NOT NULL DEFAULT 'mp3',
    quality TEXT NOT NULL DEFAULT 'best',
    embed_metadata INTEGER NOT NULL DEFAULT 1,
    embed_thumbnail INTEGER NOT NULL DEFAULT 1,
    embed_subtitles INTEGER NOT NULL DEFAULT 0,
    output_dir TEXT,
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at TEXT NOT NULL DEFAULT (datetime('now'))
);
