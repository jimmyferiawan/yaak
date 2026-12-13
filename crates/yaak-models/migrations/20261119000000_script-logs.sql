-- console.* output captured from request scripts
ALTER TABLE http_responses ADD COLUMN script_logs TEXT NOT NULL DEFAULT '[]';
