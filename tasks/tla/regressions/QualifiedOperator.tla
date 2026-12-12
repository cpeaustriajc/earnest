---- MODULE QualifiedOperator ----
VARIABLE x
M(p) == INSTANCE QualifiedLeaf WITH k <- p
B(t) == INSTANCE QualifiedMiddle WITH p <- t
Apply(Op(_,_),arg) == Op(arg,TRUE)
One(F(_)) == F(x)
Three(G(_,_,_)) == G(x,TRUE,FALSE)
Read == Apply(M!Pick,x)
ReadLocal == LET L(s) == INSTANCE QualifiedLeaf WITH k <- s IN Apply(L!Pick,x)
ReadNested == Three(B!N!Pick)
Init == x=0
Next == x'=1
Inv == Read = <<x,TRUE>> /\ ReadLocal = Read /\ ReadNested = <<<<x,TRUE>>,FALSE>> /\ One(M!Only)=x
Zero == x=0
====
