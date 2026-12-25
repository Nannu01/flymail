-- Version 0.6.0: what to use of each account, and the agents.

-- What is off is neither synchronized nor shown; what was downloaded stays.
ALTER TABLE accounts ADD COLUMN use_mail INTEGER NOT NULL DEFAULT 1;
ALTER TABLE accounts ADD COLUMN use_calendar INTEGER NOT NULL DEFAULT 1;
ALTER TABLE accounts ADD COLUMN use_contacts INTEGER NOT NULL DEFAULT 1;

-- What an agent did can be taken back from its activity: the operations, in JSON.
ALTER TABLE audit_log ADD COLUMN undo TEXT;
ALTER TABLE audit_log ADD COLUMN undone_at INTEGER;
CREATE INDEX pending_ops_agents ON pending_ops(state) WHERE origin = 'mcp';
