import {
  type Json,
  LockValue,
  MapValue,
  ModelValue,
  OwnedLockValue,
  QueueValue,
  REQUEST_STAGES,
  RequestValue,
  RetryValue,
  type Row,
  SequenceValue,
  SetValue,
  TIMER_STAGES,
  TimerValue,
  frozen,
  isJsonList,
  isJsonObject,
  isRecord,
  toJson,
} from "./values.ts";

/** The most values `Declaration.values` will list before it throws instead. */
export const MOST_VALUES_LISTED = 1_000_000;

/**
 * What one kind of declaration knows about its values. `rest` is where a field of this kind
 * starts when it has no `.initial`; `null` means it starts at every value. `adopt` turns what
 * `.initial` accepts into a value, and `decode` reads a value back from its JSON form, throwing
 * when the JSON is of another kind. `libraryKind` is the kind of the first part whose values are
 * objects of this library, or `null` when every value is plain JavaScript. `source` is the `m`
 * expression that builds it. `fields` is a record's declaration of each field, and `inner` the
 * declaration an optional adds `null` to; other kinds leave both out.
 */
export interface Shape<Value, In = Value> {
  readonly kind: string;
  readonly source: string;
  readonly count: number;
  readonly libraryKind: string | null;
  readonly fields?: Fields;
  readonly inner?: Declaration<unknown, never>;
  readonly rest: { readonly value: Value } | null;
  values(): readonly Value[];
  has(value: unknown): value is Value;
  adopt(value: In): Value;
  decode(json: Json): unknown;
}

const shown = (value: unknown): string =>
  value === undefined || typeof value === "function" || typeof value === "symbol"
    ? String(value)
    : JSON.stringify(isRecord(value) || value instanceof ModelValue ? toJson(value) : value);

const unreadable = (kind: string, json: Json): Error =>
  new Error(`${JSON.stringify(json)} can't be read as a ${kind}`);

const optionalOf = <Value, In>(
  inner: Shape<Value, In>,
  declared: Declaration<unknown, never>,
): Shape<Value | null, In | null> => ({
  kind: "optional",
  source: `${inner.source}.optional()`,
  count: inner.count + 1,
  libraryKind: inner.libraryKind,
  inner: declared,
  rest: null,
  values: () => [null, ...inner.values()],
  has: (value): value is Value | null => value === null || inner.has(value),
  adopt: (value) => (value === null ? null : inner.adopt(value)),
  decode: (json) => (json === null ? null : inner.decode(json)),
});

/**
 * The finite set of values a field, an input or a collection member can take. Build one with
 * `m.boolean()`, `m.int(low, high)` and the other builders; it is a plain value, so one declaration
 * can be shared by several fields and models. `.optional()` and `.initial(value)` give back a
 * new declaration and leave this one as it was.
 */
export class Declaration<Value, In = Value> {
  readonly #shape: Shape<Value, In>;
  readonly #initial: { readonly value: Value } | null;

  /** Model files use the `m` builders instead of calling this. */
  constructor(shape: Shape<Value, In>, initial: { readonly value: Value } | null = null) {
    this.#shape = shape;
    this.#initial = initial;
  }

  /** What was declared, in words: `"enum"`, `"number"`, `"set"` and so on. */
  get kind(): string {
    return this.#shape.kind;
  }

  /** How many values the declaration has. Very large counts are approximate. */
  get count(): number {
    return this.#shape.count;
  }

  /**
   * Where the values are not plain JavaScript, the kind of the first part that holds objects of
   * this library, such as `SetValue`: `"set"` for `m.set(item)`, also inside `.optional()` or a
   * record. `null` when every value is a boolean, a number, a text, `null` or a record of those,
   * values that any JavaScript code can hold, copy and compare by content.
   */
  get libraryKind(): string | null {
    return this.#shape.libraryKind;
  }

  /**
   * The `m` expression that declares the same values, as a model file writes it, such as
   * `m.int(0, 3).optional()` or `m.record({ seat: m.enum(["A", "B"]) })`. It leaves out
   * `.initial`. Code that writes model files puts it after `m.model`'s field names.
   */
  get source(): string {
    return this.#shape.source;
  }

  /**
   * For a declaration made with `m.record`, the declaration of each field, as given to
   * `m.record`; `null` for every other kind, an optional record included. Code that checks a
   * value field by field reads it, as `@earnestjs/xstate` does to let an optional field inside a
   * record be missing.
   */
  get fields(): Fields | null {
    return this.#shape.fields ?? null;
  }

  /**
   * For a declaration made with `.optional()`, the same declaration without `null` and without
   * `.initial`; `null` for every other kind. Code that checks a value against the declaration
   * step by step reads it, as `fields` is read for a record.
   */
  get inner(): Declaration<unknown, never> | null {
    return this.#shape.inner ?? null;
  }

  /**
   * Every value, in the order the checker tries them: `false` before `true`, numbers upward,
   * enum values as listed, `null` before the values of an optional, a record's fields in the
   * order declared with the first one changing slowest. Throws when there are more than
   * `MOST_VALUES_LISTED`.
   */
  values(): readonly Value[] {
    if (this.#shape.count > MOST_VALUES_LISTED) {
      throw new Error(
        `this ${this.kind} has ${this.#shape.count} values, too many to list; declare a smaller one`,
      );
    }
    return this.#shape.values();
  }

  /** Whether `value` is one of the declared values. Any value may be asked about. */
  has(value: unknown): value is Value {
    return this.#shape.has(value);
  }

  /**
   * The values a field declared this way starts at: the `.initial` value when there is one;
   * otherwise the empty, free, idle or zero value of a collection, lock, timer, request or
   * retry; otherwise every value.
   */
  starts(): readonly Value[] {
    if (this.#initial !== null) {
      return [this.#initial.value];
    }
    return this.#shape.rest === null ? this.values() : [this.#shape.rest.value];
  }

  /**
   * Reads a value from the form `earnest verify --json` prints. The result may lie outside the
   * declaration, as a value on an out-of-range path does, so check it with `has`. Throws when
   * the JSON is of another kind altogether, such as text where a set is declared.
   */
  fromJson(json: Json): unknown {
    return this.#shape.decode(json);
  }

  /** The same declaration, starting at `value`. Throws when `value` is not a declared value. */
  initial(value: In): Declaration<Value, In> {
    const adopted = frozen(this.#shape.adopt(value));
    if (!this.#shape.has(adopted)) {
      throw new Error(`${shown(adopted)} is not a value of this ${this.kind}`);
    }
    return new Declaration(this.#shape, { value: adopted });
  }

  /**
   * The same declaration with `null` as one more value. Without `.initial` it then starts at
   * every value, `null` included. Throws for a declaration that is already optional and for a
   * lock with an owner, whose free state is already `null`.
   */
  optional(): Declaration<Value | null, In | null> {
    if (this.kind === "optional" || this.kind === "owned lock") {
      throw new Error(`an ${this.kind} can't be made optional: it already has a null value`);
    }
    return new Declaration(
      optionalOf(this.#shape, new Declaration<Value, In>(this.#shape)),
      this.#initial,
    );
  }
}

/**
 * The value a field declared as `declared` starts at when it is given `value` as `.initial`
 * would be. Throws when `value` is not a value of the declaration.
 */
export const startingAt = (declared: Declaration<unknown, never>, value: unknown): unknown => {
  const given: Declaration<unknown, unknown> = declared;
  return given.initial(value).starts()[0];
};

/** The fields of a model or a record, or the inputs of an action: a declaration for each name. */
export type Fields = Readonly<Record<string, Declaration<unknown, never>>>;

const combinationCount = (
  entries: readonly (readonly [string, Declaration<unknown, never>])[],
): number => entries.reduce((total, [, declared]) => total * declared.count, 1);

/**
 * Every row of values the declarations in `entries` give, in the order the checker tries an
 * action's inputs: the first name varies fastest.
 */
export const rowsOf = (
  entries: readonly (readonly [string, Declaration<unknown, never>])[],
): readonly Row[] =>
  entries.reduceRight<Row[]>(
    (rest, [name, declared]) =>
      rest.flatMap((later) => declared.values().map((value) => ({ [name]: value, ...later }))),
    [{}],
  );

/**
 * Every combination of one value for each of `fields`, in the order `explore` tries an action's
 * inputs: the first field varies fastest, each through its values in the order of `values()`.
 * Gives one empty row when there are no fields. Throws, before it lists any, when there are more
 * than `MOST_VALUES_LISTED` combinations.
 */
export const combinationsOf = (fields: Fields): readonly Row[] => {
  const entries = Object.entries(fields);
  const count = combinationCount(entries);
  if (count > MOST_VALUES_LISTED) {
    throw new Error(
      `these fields have ${count} combinations of values, too many to list; declare fewer values`,
    );
  }
  return rowsOf(entries);
};

/** The type of the values a declaration has. */
export type ValueOf<Declared> =
  Declared extends Declaration<infer Value, infer _In> ? Value : never;

/** The object type with one read-only property per declared name. */
export type StateOf<DeclaredFields extends Fields> = {
  readonly [Name in keyof DeclaredFields]: ValueOf<DeclaredFields[Name]>;
};

const plain = (kind: string, json: Json): Json => {
  if (typeof json === "object") {
    throw unreadable(kind, json);
  }
  return json;
};

const same = <Value>(value: Value): Value => value;

/** Declares a field that is `true` or `false`. */
export const booleanOf = (): Declaration<boolean> =>
  new Declaration({
    kind: "boolean",
    source: "m.boolean()",
    libraryKind: null,
    count: 2,
    rest: null,
    values: () => [false, true],
    has: (value): value is boolean => typeof value === "boolean",
    adopt: same,
    decode: (json) => plain("boolean", json),
  });

/**
 * Declares a whole number from `low` to `high`, both included. Arithmetic that leaves the range is
 * not an error in the action: the checker reports the state as out of range. Throws when a bound
 * is not a whole number or `low` is above `high`.
 */
export const int = (low: number, high: number): Declaration<number> => {
  if (!Number.isSafeInteger(low) || !Number.isSafeInteger(high) || low > high) {
    throw new Error(`m.int(${low}, ${high}) needs two whole numbers, the lower one first`);
  }
  return new Declaration({
    kind: "number",
    source: `m.int(${low}, ${high})`,
    libraryKind: null,
    count: high - low + 1,
    rest: null,
    values: () => Array.from({ length: high - low + 1 }, (_, position) => low + position),
    has: (value): value is number =>
      typeof value === "number" && Number.isInteger(value) && low <= value && value <= high,
    adopt: same,
    decode: (json) => plain("number", json),
  });
};

const choice = <Value extends string | number | boolean>(
  builder: string,
  options: readonly Value[],
): Declaration<Value> => {
  const listed = [...options];
  if (listed.length === 0 || new Set(listed).size !== listed.length) {
    throw new Error(`${builder} needs a list of one or more different values`);
  }
  if (new Set(listed.map((option) => typeof option)).size !== 1) {
    throw new Error(`${builder} needs values that are all text, all numbers or all booleans`);
  }
  if (listed.some((option) => typeof option === "number" && !Number.isSafeInteger(option))) {
    throw new Error(`${builder} needs whole numbers that JavaScript holds exactly`);
  }
  return new Declaration({
    kind: "enum",
    source: `${builder}([${listed.map((option) => JSON.stringify(option)).join(", ")}])`,
    libraryKind: null,
    count: listed.length,
    rest: null,
    values: () => listed,
    has: (value): value is Value => listed.some((option) => option === value),
    adopt: same,
    decode: (json) => plain("enum", json),
  });
};

/** Declares a field that is one of the listed texts. Its type is the union of those literals. */
export const enumOf = <const Value extends string>(options: readonly Value[]): Declaration<Value> =>
  choice("m.enum", options);

/**
 * Declares a field that is one of the listed values, which are all text, all numbers or all
 * booleans. Its type is the union of those literals.
 */
export const oneOf = <const Value extends string | number | boolean>(
  options: readonly Value[],
): Declaration<Value> => choice("m.oneOf", options);

const propertyName = (name: string): string =>
  /^[A-Za-z_$][\w$]*$/.test(name) ? name : JSON.stringify(name);

const product = <Value>(
  prefixes: readonly (readonly Value[])[],
  options: readonly Value[],
): Value[][] => prefixes.flatMap((prefix) => options.map((option) => [...prefix, option]));

/**
 * Declares a record: an object with exactly the given fields. Read a field with `r.field` and
 * change one with `{ ...r, field: value }`. Compare records field by field: `===` on two records
 * compares the objects, not their content.
 */
export const record = <DeclaredFields extends Fields>(
  fields: DeclaredFields,
): Declaration<StateOf<DeclaredFields>> => {
  const entries = Object.entries(fields);
  const has = (value: unknown): value is StateOf<DeclaredFields> =>
    isRecord(value) &&
    Object.keys(value).length === entries.length &&
    entries.every(([name, declared]) => declared.has(value[name]));
  return new Declaration({
    kind: "record",
    source: `m.record({${entries.length === 0 ? "" : ` ${entries.map(([name, declared]) => `${propertyName(name)}: ${declared.source}`).join(", ")} `}})`,
    count: combinationCount(entries),
    fields: Object.freeze({ ...fields }),
    libraryKind:
      entries.find(([, declared]) => declared.libraryKind !== null)?.[1].libraryKind ?? null,
    rest: null,
    values: () =>
      entries
        .reduce<Row[]>(
          (partial, [name, declared]) =>
            partial.flatMap((prefix) =>
              declared.values().map((value) => ({ ...prefix, [name]: value })),
            ),
          [{}],
        )
        .map(frozen)
        .filter(has),
    has,
    adopt: same,
    decode: (json) => {
      if (!isJsonObject(json) || Object.keys(json).length !== entries.length) {
        throw unreadable(
          `record with the fields ${entries.map(([name]) => name).join(", ")}`,
          json,
        );
      }
      return Object.fromEntries(
        entries.map(([name, declared]) => {
          const found = json[name];
          if (found === undefined) {
            throw unreadable(`record with the field ${name}`, json);
          }
          return [name, declared.fromJson(found)];
        }),
      );
    },
  });
};

const listOf = (kind: string, json: Json): readonly Json[] => {
  if (!isJsonList(json)) {
    throw unreadable(kind, json);
  }
  return json;
};

const subsets = <Value>(items: readonly Value[]): SetValue<Value>[] =>
  items.reduce(
    (smaller, item) => [...smaller, ...smaller.map((subset) => subset.add(item))],
    [SetValue.of<Value>([])],
  );

const mapsOver = <Key, Item>(
  keys: readonly Key[],
  values: readonly Item[],
): MapValue<Key, Item>[] =>
  keys.reduce(
    (smaller, key) => [
      ...smaller,
      ...smaller.flatMap((known) => values.map((value) => known.set(key, value))),
    ],
    [MapValue.of<Key, Item>([])],
  );

/** Declares a set of values of `item`. Without `.initial` it starts empty. */
export const set = <Value>(item: Declaration<Value, never>): Declaration<SetValue<Value>> =>
  new Declaration({
    kind: "set",
    source: `m.set(${item.source})`,
    libraryKind: "set",
    count: 2 ** item.count,
    rest: { value: SetValue.of<Value>([]) },
    values: () => subsets(item.values()),
    has: (value): value is SetValue<Value> =>
      value instanceof SetValue && value.every((each) => item.has(each)),
    adopt: same,
    decode: (json) => SetValue.of(listOf("set", json).map((each) => item.fromJson(each))),
  });

const holdable = <Value>(
  builder: string,
  inside: Declaration<Value, never>,
): Declaration<Value, never> => {
  if (inside.kind === "owned lock") {
    throw new Error(
      `${builder} can't hold a lock with an owner: a free lock is already null, so reading it could not be told from reading nothing`,
    );
  }
  return inside;
};

/**
 * Declares a map from values of `key` to values of `value`. Without `.initial` it starts empty.
 * Throws when `value` is a lock with an owner.
 */
export const map = <Key, Item>(
  key: Declaration<Key, never>,
  valueDeclared: Declaration<Item, never>,
): Declaration<MapValue<Key, Item>> => {
  const value = holdable("m.map", valueDeclared);
  return new Declaration({
    kind: "map",
    source: `m.map(${key.source}, ${value.source})`,
    libraryKind: "map",
    count: (value.count + 1) ** key.count,
    rest: { value: MapValue.of<Key, Item>([]) },
    values: () => mapsOver(key.values(), value.values()),
    has: (found): found is MapValue<Key, Item> =>
      found instanceof MapValue &&
      [...found].every(([each, held]) => key.has(each) && value.has(held)),
    adopt: same,
    decode: (json) =>
      MapValue.of(
        listOf("map", json).map((pair): readonly [unknown, unknown] => {
          const [each, held, ...rest] = listOf("map entry", pair);
          if (each === undefined || held === undefined || rest.length > 0) {
            throw unreadable("map entry", pair);
          }
          return [key.fromJson(each), value.fromJson(held)];
        }),
      ),
  });
};

const lists = <Value>(items: readonly Value[], longest: number): Value[][] => {
  const all: Value[][] = [[]];
  let last: Value[][] = [[]];
  for (let length = 0; length < longest; length += 1) {
    last = product(last, items);
    all.push(...last);
  }
  return all;
};

const listCount = (each: number, longest: number): number =>
  Array.from({ length: longest + 1 }, (_, length) => each ** length).reduce(
    (total, ofLength) => total + ofLength,
    0,
  );

const wholeLimit = (builder: string, limit: number): number => {
  if (!Number.isSafeInteger(limit) || limit < 0) {
    throw new Error(`${builder} needs a whole number that is not negative, not ${limit}`);
  }
  return limit;
};

/**
 * Declares a sequence of at most `max` values of `item`. Without `.initial` it starts empty.
 * Pushing past `max` is not an error in the action: the checker reports the state as out of
 * range. Throws when `item` is a lock with an owner.
 */
export const sequence = <Value>(
  itemDeclared: Declaration<Value, never>,
  limit: { readonly max: number },
): Declaration<SequenceValue<Value>> => {
  const item = holdable("m.sequence", itemDeclared);
  const max = wholeLimit("m.sequence's max", limit.max);
  return new Declaration({
    kind: "sequence",
    source: `m.sequence(${item.source}, { max: ${max} })`,
    libraryKind: "sequence",
    count: listCount(item.count, max),
    rest: { value: SequenceValue.of<Value>([]) },
    values: () => lists(item.values(), max).map((items) => SequenceValue.of(items)),
    has: (value): value is SequenceValue<Value> =>
      value instanceof SequenceValue && value.size <= max && value.every((each) => item.has(each)),
    adopt: same,
    decode: (json) => SequenceValue.of(listOf("sequence", json).map((each) => item.fromJson(each))),
  });
};

/**
 * Declares a first-in, first-out queue of at most `capacity` values of `item`. Without
 * `.initial` it starts empty; `.initial(m.sequenceOf(a, b))` starts it with `a` at the head. Sending
 * to a full queue is not an error in the action: the checker reports the state as out of range.
 * Throws when `item` is a lock with an owner.
 */
export const queue = <Value>(
  itemDeclared: Declaration<Value, never>,
  limit: { readonly capacity: number },
): Declaration<QueueValue<Value>, QueueValue<Value> | SequenceValue<Value>> => {
  const item = holdable("m.queue", itemDeclared);
  const capacity = wholeLimit("m.queue's capacity", limit.capacity);
  return new Declaration({
    kind: "queue",
    source: `m.queue(${item.source}, { capacity: ${capacity} })`,
    libraryKind: "queue",
    count: listCount(item.count, capacity),
    rest: { value: QueueValue.of<Value>(capacity, []) },
    values: () => lists(item.values(), capacity).map((items) => QueueValue.of(capacity, items)),
    has: (value): value is QueueValue<Value> =>
      value instanceof QueueValue &&
      value.capacity === capacity &&
      value.size <= capacity &&
      value.every((each) => item.has(each)),
    adopt: (value) => QueueValue.of(capacity, value),
    decode: (json) =>
      QueueValue.of(
        capacity,
        listOf("queue", json).map((each) => item.fromJson(each)),
      ),
  });
};

const plainLock = (): Declaration<LockValue> =>
  new Declaration({
    kind: "lock",
    source: "m.lock()",
    libraryKind: "lock",
    count: 2,
    rest: { value: LockValue.of(false) },
    values: () => [LockValue.of(false), LockValue.of(true)],
    has: (value): value is LockValue => value instanceof LockValue,
    adopt: same,
    decode: (json) => {
      if (typeof json !== "boolean") {
        throw unreadable("lock", json);
      }
      return LockValue.of(json);
    },
  });

const ownedLock = <Owner>(owner: Declaration<Owner, never>): Declaration<OwnedLockValue<Owner>> => {
  if (owner.kind === "optional") {
    throw new Error("a free lock already has no owner, so the owner can't be optional");
  }
  return new Declaration({
    kind: "owned lock",
    source: `m.lock(${owner.source})`,
    libraryKind: "owned lock",
    count: owner.count + 1,
    rest: { value: OwnedLockValue.of<Owner>(null) },
    values: () => [
      OwnedLockValue.of<Owner>(null),
      ...owner.values().map((each) => OwnedLockValue.of(each)),
    ],
    has: (value): value is OwnedLockValue<Owner> =>
      value instanceof OwnedLockValue && (value.holder === null || owner.has(value.holder)),
    adopt: same,
    decode: (json) => OwnedLockValue.of(json === null ? null : owner.fromJson(json)),
  });
};

/**
 * Declares a lock. `m.lock()` is free or held; `m.lock(Owner)` also remembers which value of
 * `Owner` holds it. Without `.initial` it starts free.
 */
export function lock(): Declaration<LockValue>;
export function lock<Owner>(owner: Declaration<Owner, never>): Declaration<OwnedLockValue<Owner>>;
export function lock(
  owner?: Declaration<unknown, never>,
): Declaration<LockValue> | Declaration<OwnedLockValue<unknown>> {
  return owner === undefined ? plainLock() : ownedLock(owner);
}

const staged = <Stage extends string, Value extends ModelValue>(
  kind: string,
  stages: readonly Stage[],
  at: (stage: Stage) => Value,
  has: (value: unknown) => value is Value,
): Declaration<Value> => {
  const values = stages.map(at);
  return new Declaration({
    kind,
    source: `m.${kind}()`,
    libraryKind: kind,
    count: values.length,
    rest: values[0] === undefined ? null : { value: values[0] },
    values: () => values,
    has,
    adopt: same,
    decode: (json) => {
      const stage = stages.find((each) => each === json);
      if (stage === undefined) {
        throw unreadable(kind, json);
      }
      return at(stage);
    },
  });
};

/** Declares a timer that is idle, running or fired. Without `.initial` it starts idle. */
export const timer = (): Declaration<TimerValue> =>
  staged(
    "timer",
    TIMER_STAGES,
    TimerValue.at,
    (value): value is TimerValue => value instanceof TimerValue,
  );

/**
 * Declares an async request that is idle, pending, succeeded or failed. Without `.initial` it
 * starts idle.
 */
export const request = (): Declaration<RequestValue> =>
  staged(
    "request",
    REQUEST_STAGES,
    RequestValue.at,
    (value): value is RequestValue => value instanceof RequestValue,
  );

/**
 * Declares a count of attempts from zero to `max`. Without `.initial` it starts at zero.
 * Counting past `max` is not an error in the action: the checker reports the state as out of
 * range, so guard `again()` with `canRetry`.
 */
export const retry = (limit: { readonly max: number }): Declaration<RetryValue> => {
  const max = wholeLimit("m.retry's max", limit.max);
  return new Declaration({
    kind: "retry",
    source: `m.retry({ max: ${max} })`,
    libraryKind: "retry",
    count: max + 1,
    rest: { value: RetryValue.of(max, 0) },
    values: () => Array.from({ length: max + 1 }, (_, attempts) => RetryValue.of(max, attempts)),
    has: (value): value is RetryValue =>
      value instanceof RetryValue && value.max === max && value.attempts <= max,
    adopt: same,
    decode: (json) => {
      if (typeof json !== "number") {
        throw unreadable("retry", json);
      }
      return RetryValue.of(max, json);
    },
  });
};

const itemsOf = <Value>(over: Declaration<Value, never> | Iterable<Value>): readonly Value[] =>
  over instanceof Declaration ? over.values() : [...over];

/**
 * Whether `test` is true for every value of a declaration, or for every member of a set,
 * sequence or queue. Over a map it is given `[key, value]` pairs. True when there is nothing to
 * test.
 */
export const forall = <Value>(
  over: Declaration<Value, never> | Iterable<Value>,
  test: (item: Value) => boolean,
): boolean => itemsOf(over).every((item) => test(item));

/**
 * Whether `test` is true for some value of a declaration, or for some member of a set, sequence
 * or queue. Over a map it is given `[key, value]` pairs. False when there is nothing to test.
 */
export const exists = <Value>(
  over: Declaration<Value, never> | Iterable<Value>,
  test: (item: Value) => boolean,
): boolean => itemsOf(over).some((item) => test(item));
