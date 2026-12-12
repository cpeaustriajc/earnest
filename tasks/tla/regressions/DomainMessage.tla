---- MODULE DomainMessage ----
EXTENDS Integers, TLCExt
ASSUME AssertError("In applying the function\n<<1, 2, 3>>,\nthe first argument is:\n5\nwhich is not in its domain.\n",
                   [n \in 1..3 |-> n][5])
ASSUME ~AssertError("In applying the function\n<<1, 2, 3>>,\nthe first argument is:\n5\nwhich is not in its domain.",
                    [n \in 1..3 |-> n][5])
====
