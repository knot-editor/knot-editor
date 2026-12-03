-- Active users per team.
-- <- comment
SELECT team, count(*) AS n
-- <- keyword
--     ^ variable.member
--           ^ function.call
--                 ^ operator
--                    ^ keyword
--                       ^ variable
FROM users AS u
--   ^ type
--            ^ variable
WHERE active = true AND score > 2.5
--             ^ boolean
--                  ^ keyword.operator
--                              ^ number.float
GROUP BY team;
--    ^ keyword.operator
--           ^ punctuation.delimiter

CREATE TABLE users (
    id INT PRIMARY KEY,
--  ^ variable.member
--     ^ type.builtin
    name VARCHAR(20) DEFAULT 'x'
--               ^ number
--                   ^ attribute
--                           ^ string
);
/* done */
-- <- comment
SELECT CASE WHEN n > 1 THEN 1 END;
--     ^ keyword.conditional
--                     ^ keyword.conditional
