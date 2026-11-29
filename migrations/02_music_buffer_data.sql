CREATE TABLE IF NOT EXISTS music_buffer_data (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    url_id INTEGER NOT NULL UNIQUE,
    title TEXT NOT NULL,
    thumbnail TEXT,
    duration_secs INTEGER,
    uploader TEXT,
    output_path TEXT,
    filesize_bytes INTEGER,
    FOREIGN KEY (url_id) REFERENCES url_buffer(id) ON DELETE CASCADE
);
