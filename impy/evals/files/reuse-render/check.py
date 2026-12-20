from export import export_text

assert export_text([]) == ""
assert export_text(["a"]) == "a"
assert export_text(["a", "", "b"]) == "a\n\nb"
