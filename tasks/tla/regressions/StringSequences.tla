---- MODULE StringSequences ----
EXTENDS Sequences
ASSUME Tail("abc") = "bc"
ASSUME SubSeq("abc", 2, 1) = ""
ASSUME SubSeq("AŁB", 2, 3) = "ŁB"
ASSUME SubSeq("A😀B", 2, 3) = "😀"
ASSUME Len("A😀B") = 4
ASSUME "a" \o "bc" = "abc"
VARIABLE x
Init == x = ""
Next == x' = Tail("a" \o x)
====
