-- Calls, tables, sorting, strings and floating point.
local function fib(n) if n < 2 then return n end return fib(n - 1) + fib(n - 2) end
print(fib(27))

local numbers, seed = {}, 42
for i = 1, 120000 do seed = seed * 16807 % 2147483647; numbers[i] = seed end
table.sort(numbers)
print(numbers[1], numbers[60000])

local words = {}
for i = 1, 60000 do words[#words + 1] = string.format("%d:%s", i, ("x"):rep(i % 9)) end
local text = table.concat(words, ",")
print(#text, select(2, text:gsub("x+", "y")))

local x, y = 0.1, 0.2
for i = 1, 1500000 do x, y = x * 0.999 + y * 0.01 + 0.001, y * 0.998 - x * 0.01 end
print(string.format("%.10f %.10f", x, y))

local counts, total = {}, 0
for i = 1, 150000 do local key = "k" .. i % 5000; counts[key] = (counts[key] or 0) + i end
for _, n in pairs(counts) do total = total + n end
print(total)
