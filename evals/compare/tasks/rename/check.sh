python3 -I -c "import sys; sys.path.insert(0, '.'); import house, shapes
assert house.room() == 12 and shapes.area(2, 2) == 4 and not hasattr(shapes, 'calc')"
