import java.io.ByteArrayOutputStream;
import java.io.PrintStream;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Comparator;
import java.util.HashMap;
import java.util.HashSet;
import java.util.List;
import java.util.Set;
import tla2sany.semantic.OpDeclNode;
import tlc2.TLCGlobals;
import tlc2.tool.Action;
import tlc2.tool.StateVec;
import tlc2.tool.TLCState;
import tlc2.tool.impl.FastTool;
import tlc2.util.FP64;
import tlc2.value.IValue;
import tlc2.value.Values;
import util.SimpleFilenameToStream;
import util.ToolIO;
import util.UniqueString;

/** Prints the reachable state graph of a TLA+ module in canonical order as TLC computes it. */
public class StateDump {
    private static final class StateEntry {
        private final long fingerprint;
        private final String text;

        private StateEntry(long fingerprint, String text) {
            this.fingerprint = fingerprint;
            this.text = text;
        }
    }

    public static void main(String[] arguments) {
        String module = null;
        boolean modelValues = false;
        for (String argument : arguments) {
            if ("--model-values".equals(argument)) {
                modelValues = true;
            } else if (module == null) {
                module = argument;
            } else {
                System.err.println("Unexpected argument: " + argument);
                System.exit(2);
            }
        }
        if (module == null) {
            System.err.println("Usage: StateDump [--model-values] <Module>");
            System.exit(2);
        }

        PrintStream output = System.out;
        PrintStream quiet = new PrintStream(
                new ByteArrayOutputStream(),
                true,
                StandardCharsets.UTF_8);
        System.setOut(quiet);
        ToolIO.out = quiet;
        TLCGlobals.warn = false;

        try {
            FP64.Init(0);
            FastTool tool = new FastTool(
                    module,
                    module,
                    new SimpleFilenameToStream(),
                    new HashMap<>());

            long generated = 0;
            int depth = 0;
            Set<Long> seen = new HashSet<>();
            List<TLCState> queue = new ArrayList<>();
            List<Integer> levels = new ArrayList<>();
            List<TLCState> distinct = new ArrayList<>();

            StateVec initial = tool.getInitStates();
            generated += initial.size();
            for (int i = 0; i < initial.size(); i++) {
                TLCState state = initial.elementAt(i);
                long fingerprint = state.fingerPrint();
                if (seen.add(fingerprint)) {
                    queue.add(state);
                    levels.add(1);
                    distinct.add(state);
                    if (depth < 1) {
                        depth = 1;
                    }
                }
            }

            Action[] actions = tool.getActions();
            if (actions.length > 0) {
                int cursor = 0;
                while (cursor < queue.size()) {
                    TLCState current = queue.get(cursor);
                    int level = levels.get(cursor);
                    cursor++;
                    for (Action action : actions) {
                        StateVec successors = tool.getNextStates(action, current);
                        generated += successors.size();
                        for (int i = 0; i < successors.size(); i++) {
                            TLCState next = successors.elementAt(i);
                            long fingerprint = next.fingerPrint();
                            if (seen.add(fingerprint)) {
                                int nextLevel = level + 1;
                                queue.add(next);
                                levels.add(nextLevel);
                                distinct.add(next);
                                if (nextLevel > depth) {
                                    depth = nextLevel;
                                }
                            }
                        }
                    }
                }
            }

            OpDeclNode[] variables = tool.getSpecProcessor().getVariablesNodes().clone();
            Arrays.sort(variables, Comparator.comparing(node -> node.getName().toString()));

            List<StateEntry> entries = new ArrayList<>(distinct.size());
            for (TLCState state : distinct) {
                long canonical = FP64.New();
                for (OpDeclNode variable : variables) {
                    IValue value = state.lookup(variable.getName());
                    canonical = value.fingerPrint(canonical);
                }
                if (variables.length == 1 && canonical != state.fingerPrint()) {
                    throw new IllegalStateException(
                            "Canonical fingerprint mismatch for single-variable spec: "
                                    + String.format("%016x", canonical)
                                    + " != "
                                    + String.format("%016x", state.fingerPrint()));
                }
                String formatted = formatState(state, variables);
                entries.add(new StateEntry(canonical, formatted));
            }

            entries.sort(Comparator.comparing((StateEntry entry) -> entry.text)
                    .thenComparingLong(entry -> entry.fingerprint));

            output.println(
                    "generated=" + generated
                            + " distinct=" + entries.size()
                            + " depth=" + depth);
            for (StateEntry entry : entries) {
                String label = modelValues
                        ? "<model>"
                        : String.format("%016x", entry.fingerprint);
                output.println("state " + label);
                if (!entry.text.isEmpty()) {
                    output.println(entry.text);
                }
            }
        } catch (Throwable error) {
            System.setOut(output);
            error.printStackTrace(System.err);
            System.exit(1);
        }
    }

    private static String formatState(TLCState state, OpDeclNode[] variables) {
        if (variables.length == 0) {
            return "";
        }
        if (variables.length == 1) {
            UniqueString name = variables[0].getName();
            IValue value = state.lookup(name);
            return name.toString() + " = " + Values.ppr(value);
        }
        StringBuilder builder = new StringBuilder();
        for (int i = 0; i < variables.length; i++) {
            if (i > 0) {
                builder.append('\n');
            }
            UniqueString name = variables[i].getName();
            IValue value = state.lookup(name);
            builder.append("/\\ ")
                    .append(name.toString())
                    .append(" = ")
                    .append(Values.ppr(value));
        }
        return builder.toString();
    }
}
