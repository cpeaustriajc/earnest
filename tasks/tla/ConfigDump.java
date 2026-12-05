import java.util.ArrayList;
import java.util.Hashtable;
import java.util.List;
import java.util.Map;
import java.util.TreeMap;
import tlc2.tool.impl.ModelConfig;
import tlc2.util.Vect;
import tlc2.value.impl.SetEnumValue;

/** Prints what TLC's own reader takes from each configuration file, one line per file. */
public class ConfigDump {
    static String value(Object value) {
        if (value instanceof SetEnumValue) {
            SetEnumValue set = (SetEnumValue) value;
            List<String> items = new ArrayList<>();
            for (int at = 0; at < set.elems.size(); at++) {
                items.add(value(set.elems.elementAt(at)));
            }
            return "{" + String.join(",", items) + "}";
        }
        return String.valueOf(value);
    }

    static String names(Vect list) {
        List<String> items = new ArrayList<>();
        for (int at = 0; at < list.size(); at++) {
            items.add(String.valueOf(list.elementAt(at)));
        }
        return "[" + String.join("|", items) + "]";
    }

    static String line(Vect line) {
        StringBuilder out = new StringBuilder(String.valueOf(line.elementAt(0)));
        if (line.size() > 2) {
            List<String> arguments = new ArrayList<>();
            for (int at = 1; at < line.size() - 1; at++) {
                arguments.add(value(line.elementAt(at)));
            }
            out.append("(").append(String.join(",", arguments)).append(")");
        }
        return out.append("=").append(value(line.elementAt(line.size() - 1))).toString();
    }

    static String lines(String module, Vect list) {
        List<String> items = new ArrayList<>();
        for (int at = 0; at < list.size(); at++) {
            items.add(module + line((Vect) list.elementAt(at)));
        }
        return String.join("|", items);
    }

    public static void main(String[] files) {
        for (String file : files) {
            StringBuilder out = new StringBuilder(file).append("\t");
            try {
                ModelConfig config = new ModelConfig(file, null);
                config.parse();
                out.append("init=").append(config.getInit());
                out.append(";next=").append(config.getNext());
                out.append(";spec=").append(config.getSpec());
                out.append(";view=").append(config.getView());
                out.append(";symmetry=").append(config.getSymmetry());
                out.append(";alias=").append(config.getAlias());
                out.append(";periodic=").append(config.getPeriodic());
                out.append(";reward=").append(config.getRLReward());
                out.append(";deadlock=").append(config.getCheckDeadlock());
                out.append(";constants=[").append(lines("", config.getConstants()));
                List<String> moduleLines = new ArrayList<>();
                for (Map.Entry<Object, Object> entry : new TreeMap<Object, Object>(config.getModConstants()).entrySet()) {
                    moduleLines.add(lines(entry.getKey() + ":", (Vect) entry.getValue()));
                }
                out.append("];modconstants=[").append(String.join("|", moduleLines));
                List<String> overrides = new ArrayList<>();
                for (Map.Entry<String, String> entry : new TreeMap<>(config.getOverrides()).entrySet()) {
                    overrides.add(entry.getKey() + "<-" + entry.getValue());
                }
                out.append("];overrides=[").append(String.join("|", overrides));
                List<String> moduleOverrides = new ArrayList<>();
                for (Map.Entry<Object, Object> module : new TreeMap<Object, Object>(config.getModOverrides()).entrySet()) {
                    for (Map.Entry<Object, Object> entry : new TreeMap<Object, Object>((Hashtable<?, ?>) module.getValue()).entrySet()) {
                        moduleOverrides.add(module.getKey() + ":" + entry.getKey() + "<-" + entry.getValue());
                    }
                }
                out.append("];modoverrides=[").append(String.join("|", moduleOverrides));
                out.append("];invariants=").append(names(config.getInvariants()));
                out.append(";properties=").append(names(config.getProperties()));
                out.append(";constraints=").append(names(config.getConstraints()));
                out.append(";actionconstraints=").append(names(config.getActionConstraints()));
                out.append(";postconditions=").append(names(config.getPostConditions()));
                out.append(";possible=").append(names(config.getPossible()));
            } catch (Throwable error) {
                out.append("ERROR");
            }
            System.out.println(out);
        }
    }
}
