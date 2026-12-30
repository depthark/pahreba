python3 -I -c "import sys; sys.path.insert(0, '.'); from text import slug, shout
assert slug('Hello,  World!') == 'hello-world' and slug(' A b ') == 'a-b' and shout('a') == 'A'"
