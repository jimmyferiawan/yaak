-- JavaScript run before sending (pre-request) and after receiving (post-response)
ALTER TABLE http_requests ADD COLUMN pre_request_script TEXT NOT NULL DEFAULT '';
ALTER TABLE http_requests ADD COLUMN post_response_script TEXT NOT NULL DEFAULT '';

-- pm.test() results from the post-response script
ALTER TABLE http_responses ADD COLUMN test_results TEXT NOT NULL DEFAULT '[]';
