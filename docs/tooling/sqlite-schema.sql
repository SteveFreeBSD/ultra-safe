CREATE TABLE IF NOT EXISTS guesses (
    id INTEGER PRIMARY KEY,
    ts INTEGER NOT NULL,
    round INTEGER NOT NULL,
    ip TEXT NOT NULL,
    msg TEXT NOT NULL,
    ok INTEGER NOT NULL,
    blocked INTEGER NOT NULL,
    method TEXT NOT NULL,
    proto TEXT NOT NULL,
    ua TEXT,
    port INTEGER,
    too_low INTEGER,
    too_high INTEGER,
    bulls INTEGER,
    cows INTEGER
);
