-- Phase 2 (Gmail read): explainable categories and Gmail attachment handles.

-- Why the classifier chose the category ("Perché è qui?"), e.g. 'rule:domain:amazon.it',
-- 'provider:CATEGORY_PROMOTIONS', 'heuristic:list-unsubscribe+bulk'.
ALTER TABLE messages ADD COLUMN category_reason TEXT;

-- Gmail `attachmentId`: needed to download the part with `messages.attachments.get`.
ALTER TABLE attachments ADD COLUMN remote_id TEXT;
