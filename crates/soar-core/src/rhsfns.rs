//! The right-hand-side function table (Lean `Soar/Rhs.lean`: `rhsFunctions`), in the order the
//! kernel registers them. Fields: name, registered by the kernel, literalizes its arguments,
//! returns a value.

pub struct RhsFn {
    pub name: &'static str,
    pub kernel: bool,
    pub literalizes: bool,
    pub value: bool,
}

const fn f(name: &'static str, literalizes: bool, value: bool) -> RhsFn {
    RhsFn { name, kernel: true, literalizes, value }
}

pub static RHS_FUNCTIONS: &[RhsFn] = &[
    f("count", false, false),
    f("dont-learn", false, false),
    f("force-learn", false, false),
    f("halt", false, false),
    f("link-stm-to-ltm", false, false),
    f("wait", false, false),
    f("write", false, false),
    f("trace", false, false),
    f("log", false, false),
    f("@", false, false),
    f("capitalize-symbol", false, true),
    f("crlf", false, false),
    f("dc", false, true),
    f("make-constant-symbol", false, true),
    f("strlen", false, true),
    f("timestamp", false, true),
    f("trim", false, true),
    f("string", true, true),
    f("accept", false, false),
    f("deep-copy", false, true),
    f("ifeq", false, true),
    f("from-st-xml", false, false),
    f("+", true, true),
    f("*", true, true),
    f("-", true, true),
    f("/", true, true),
    f("div", true, true),
    f("size", true, true),
    f("sum", true, true),
    f("product", true, true),
    f("mod", true, true),
    f("min", true, true),
    f("max", true, true),
    f("set-count", true, true),
    f("set-sum", true, true),
    f("set-multiply", true, true),
    f("set-min", true, true),
    f("set-max", true, true),
    f("set-range", true, true),
    f("set-mean", true, true),
    f("set-stdev", true, true),
    f("sin", true, true),
    f("cos", true, true),
    f("atan2", true, true),
    f("sqrt", true, true),
    f("abs", true, true),
    f("int", true, true),
    f("float", true, true),
    f("round-off-heading", true, true),
    f("round-off", true, true),
    f("compute-heading", true, true),
    f("compute-range", true, true),
    f("extrapolate-x-position", true, true),
    f("extrapolate-y-position", true, true),
    f("select-point-closest-to-vector", true, true),
    f("haversine", true, true),
    f("compute-dice-probability", true, true),
    f("rand-int", true, true),
    f("rand-float", true, true),
    RhsFn { name: "concat", kernel: false, literalizes: false, value: true },
];

/// `Parse.valueFns`.
pub fn is_value_fn(name: &str) -> bool {
    RHS_FUNCTIONS.iter().any(|r| r.value && r.name == name)
}
