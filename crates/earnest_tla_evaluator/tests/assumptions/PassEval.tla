---- MODULE PassEval ----
EXTENDS TLC, TLCExt, Sequences
Apply(Operator(_)) == 1 \in Operator({1, "a"})
ASSUME PrintT(Apply(TLCEval))
ASSUME AssertError("Attempted to apply the operator overridden by the Java method\npublic static tlc2.value.impl.Value tlc2.module.Sequences.SelectSeq(tlc2.value.impl.Value,tlc2.value.impl.Value),\nbut it produced the following error:\nAttempted to compare string \"a\" with non-string:\n1",
                   SelectSeq(<<{1, "a"}>>, LAMBDA item : item = 1))
ASSUME AssertError("Attempted to apply the operator overridden by the Java method\npublic static tlc2.value.impl.Value tlc2.module.TLCEval.tlcEval(tlc2.tool.impl.Tool,tla2sany.semantic.ExprOrOpArgNode[],tlc2.util.Context,tlc2.tool.TLCState,tlc2.tool.TLCState,int,tlc2.tool.coverage.CostModel),\nbut it produced the following error:\nAttempted to compare string \"a\" with non-string:\n1",
                   1 \in TLCEval({1, "a"}))
====
