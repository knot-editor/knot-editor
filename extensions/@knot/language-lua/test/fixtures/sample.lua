#!/usr/bin/env lua
-- <- keyword.directive
--- A documented module.
-- <- comment.documentation
---@param name string
-- <- comment.documentation
local M = {}
-- <- keyword
--    ^ constant
local version <const> = "1.0"
-- <- keyword
--    ^ variable
--             ^ attribute
--                      ^ string
local function helper(x, ...)
-- <- keyword
--    ^ keyword.function
--             ^ function
--                    ^ variable.parameter
--                       ^ variable.parameter.builtin
    if x == nil then
--  ^ keyword.conditional
--       ^ operator
--          ^ constant.builtin
--              ^ keyword.conditional
        return "missing"
--      ^ keyword.return
--             ^ string
    else
--  ^ keyword.conditional
        return "hi " .. name
--             ^ string
--                   ^ operator
--                      ^ variable
    end
--  ^ keyword.conditional
end
-- <- keyword.function
function M.greet(name)
-- <- keyword.function
--         ^ function
--               ^ variable.parameter
    print("hi", name)
--  ^ function.builtin
--        ^ string
    return _VERSION
--         ^ constant.builtin
end
function M:method(a, b)
-- <- keyword.function
--         ^ function.method
--                ^ variable.parameter
    self.a = a
--  ^ variable.builtin
--       ^ variable.member
--         ^ operator
    goto done
--  ^ keyword
--       ^ label
    ::done::
--    ^ label
    return self
end
-- <- keyword.function
local doubled = 2 * 10
-- <- keyword
--              ^ number
--                ^ operator
local flag = true
-- <- keyword
--           ^ boolean
local t = {
-- <- keyword
--        ^ constructor
    key = "va\nl",
--  ^ property
--           ^ string.escape
    nested = { deep = {} },
--  ^ property
--             ^ property
    [1] = "one",
--        ^ string
}
local m = string.match("123", "%d+")
-- <- keyword
--        ^ module.builtin
--               ^ function.call
--                     ^ string
--                             ^ string.regexp
local floor = math.floor(1.5)
-- <- keyword
--            ^ module.builtin
--                 ^ function.call
--                       ^ number
while doubled > 0 do
-- <- keyword.repeat
--            ^ operator
--                ^ keyword.repeat
    doubled = doubled - 1
    if doubled == 0 then break end
--                       ^ keyword
end
-- <- keyword.repeat
for i = 1, 10 do
-- <- keyword.repeat
--            ^ keyword.repeat
    doubled = doubled + i
--                    ^ operator
end
repeat
-- <- keyword.repeat
    doubled = doubled - 1
until doubled <= 0
-- <- keyword.repeat
--            ^ operator
local ok = require("module")
-- <- keyword
--         ^ function.builtin
--                 ^ string
local both = present and ready or not missing
-- <- keyword
--    ^ variable
--                   ^ keyword.operator
--                             ^ keyword.operator
--                                ^ keyword.operator
--[[ a block comment ]]
-- <- comment
return M
