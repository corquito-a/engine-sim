// Reference oracle for the `.mr` front end.
//
// The original front end is a flex scanner plus a bison LALR parser, and
// neither tool exists in this environment. Everything downstream of the parser
// does compile, though: the piranha IR, definition resolution, validation, node
// generation and the whole `scripting/` binding layer. This driver feeds the
// IR that `engine-sim-script` (the Rust port) produced straight into those
// stages, which is what makes the port verifiable:
//
//   script_reference --ir  <dump.txt>
//       Rebuild the piranha IR from the Rust dump and re-emit it. Comparing
//       the two texts proves the Rust parser produced the same IR objects the
//       original parser would have (see `compare_ir.py`).
//
//   script_reference --run <root.mr> <dump.txt> [steps]
//   script_reference --resolved <root.mr> <dump.txt>
//   script_reference --errors <root.mr> <dump.txt>
//   script_reference --graph  <root.mr> <dump.txt>
//       Build the node graph the IR generates (`IrCompilationUnit::build`) and
//       dump its structure: containers, nodes, ports and connections. This is
//       what the port's node generation is compared against before any of it
//       executes.
//   script_reference --settings <root.mr> <dump.txt>
//       build, initialize and execute, then dump the application settings the
//       script wrote (`S,...` lines).
//   script_reference --app-state <root.mr> <dump.txt>
//       the same, one layer up: what `EngineSimApplication::configure()` would
//       derive from those settings -- the five unit strings and the eleven
//       linear colours, as `name<TAB>value` lines with each colour as four
//       `f32` bit patterns. This is the oracle for `graph_dump --app-state`,
//       which calls `Configuration::from_settings`; the APPSTATE gate compares
//       them over every script in `assets/`.
//   script_reference --objects <root.mr> <dump.txt>
//       build, initialize, execute, then generate and dump the objects the data
//       nodes produce (`O,...` lines) -- the first of M4's classes, `function`.
//   script_reference --engine <root.mr> <dump.txt>
//       build, initialize and execute, then dump the engine the script
//       configured (`E,...` lines) without stepping the simulation. This is
//       what M4 -- `es_script`'s own node classes -- has to reproduce first: the
//       header is the engine's parameters, not its behaviour.
//   script_reference --execute <root.mr> <dump.txt>
//       build, initialize and execute, and let the nodes that write do it: a
//       `console_out` prints its input to stdout. A node that throws ends the
//       run with the message on stderr and exit status 1.
//   script_reference --values <root.mr> <dump.txt>
//       build, initialize and execute, then read every port's value through
//       `fullCompute` and print `V,<node>,<port>,<type>,<text>`. The type's
//       channel name is the fifth field when the port has no text form (a
//       vector, an engine concept), and `-,-` when it is unconnected.
//       Rebuild the IR, run resolve/validate/build/execute exactly like
//       `EngineSimApplication::loadScript`, then dump the resulting engine and
//       a deterministic simulation trace.
//
// The dump format is produced by `engine_sim_script::dump`; see that module for
// the grammar. Only `specified` is carried for tokens (`empty` and `valid` are
// never consulted by piranha or the scripting layer).

#include <algorithm>
#include <chrono>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <unistd.h>
#include <filesystem>
#include <fstream>
#include <map>
#include <memory>
#include <set>
#include <sstream>
#include <string>
#include <vector>

// The re-emitter needs to read a handful of tokens that piranha keeps
// protected and exposes only through lossy accessors (`IrNode::getTypeToken()`
// slices away `data`). Widening access for one translation unit keeps the
// reference build byte-identical to the original sources.
#define protected public
#include <piranha/include/piranha.h>
#undef protected

#include "core_trace_common.h"
#include "yds_color_transcript.h"

// The shell of the scripting layer, minus the window/rendering half.
// `piranha/test/test_rules.cpp`: the rules the original's own test suite runs
// against. Selected with `PARITY_RULES=test`; see `run_conformance.py`.
#include "test_rules.h"

#include "compiler.h"
#include "actions.h"
#include "vehicle.h"
#include "transmission.h"

// ------------------------------------------------------------ S-expressions

namespace sx {

struct Node {
    bool isList = false;
    std::string atom;
    std::vector<Node> items;

    /// First child whose head atom is `head`.
    const Node *child(const std::string &head) const {
        for (const Node &item : items) {
            if (!item.isList || item.items.empty() || item.items[0].isList) continue;
            if (item.items[0].atom == head) return &item;
        }

        return nullptr;
    }

    const std::string &head() const { return items[0].atom; }

    bool flag(int index) const { return items[index].atom == "1"; }

    std::string text(int index) const { return items[index].atom; }

    int count() const { return (int)items.size(); }
};

class Reader {
public:
    explicit Reader(const std::string &text) : m_text(text) { /* void */ }

    bool eof() {
        skip();
        return m_pos >= m_text.size();
    }

    Node read() {
        skip();
        Node node;

        if (m_pos >= m_text.size()) {
            fail("unexpected end of input");
        }

        if (m_text[m_pos] == '(') {
            ++m_pos;
            node.isList = true;

            for (;;) {
                skip();
                if (m_pos >= m_text.size()) fail("unterminated list");
                if (m_text[m_pos] == ')') {
                    ++m_pos;
                    break;
                }
                node.items.push_back(read());
            }
        }
        else if (m_text[m_pos] == '"') {
            node.atom = readString();
        }
        else {
            const size_t start = m_pos;
            while (m_pos < m_text.size()) {
                const char c = m_text[m_pos];
                if (std::isspace((unsigned char)c) || c == '(' || c == ')' || c == '"') break;
                ++m_pos;
            }
            node.atom = m_text.substr(start, m_pos - start);
        }

        return node;
    }

private:
    void fail(const char *message) {
        std::fprintf(stderr, "ir dump: %s at offset %zu\n", message, m_pos);
        std::exit(1);
    }

    void skip() {
        while (m_pos < m_text.size()) {
            const char c = m_text[m_pos];
            if (std::isspace((unsigned char)c)) {
                ++m_pos;
            }
            else if (c == ';') {
                while (m_pos < m_text.size() && m_text[m_pos] != '\n') ++m_pos;
            }
            else {
                break;
            }
        }
    }

    std::string readString() {
        std::string out;
        ++m_pos; // opening quote

        while (m_pos < m_text.size()) {
            const char c = m_text[m_pos++];
            if (c == '"') return out;

            if (c != '\\') {
                out.push_back(c);
                continue;
            }

            if (m_pos >= m_text.size()) break;
            const char escaped = m_text[m_pos++];
            switch (escaped) {
                case 'n': out.push_back('\n'); break;
                case 't': out.push_back('\t'); break;
                case 'r': out.push_back('\r'); break;
                default: out.push_back(escaped); break;
            }
        }

        fail("unterminated string");
        return out;
    }

    const std::string &m_text;
    size_t m_pos = 0;
};

/// Emits a string the way Rust's `{:?}` + explicit escaping does.
static void writeString(std::string &out, const std::string &text) {
    out.push_back('"');
    for (char c : text) {
        switch (c) {
            case '"': out += "\\\""; break;
            case '\\': out += "\\\\"; break;
            case '\n': out += "\\n"; break;
            case '\t': out += "\\t"; break;
            case '\r': out += "\\r"; break;
            default: out.push_back(c); break;
        }
    }
    out.push_back('"');
}

} // namespace sx

// --------------------------------------------------------------- IR builder

using piranha::IrAttribute;
using piranha::IrAttributeDefinition;
using piranha::IrAttributeDefinitionList;
using piranha::IrAttributeList;
using piranha::IrBinaryOperator;
using piranha::IrCompilationUnit;
using piranha::IrImportStatement;
using piranha::IrNode;
using piranha::IrNodeDefinition;
using piranha::IrNodeList;
using piranha::IrTokenInfo_bool;
using piranha::IrTokenInfo_float;
using piranha::IrTokenInfo_int;
using piranha::IrTokenInfo_string;
using piranha::IrUnaryOperator;
using piranha::IrValue;
using piranha::IrValueBool;
using piranha::IrValueFloat;
using piranha::IrValueInt;
using piranha::IrValueLabel;
using piranha::IrValueNodeRef;
using piranha::IrValueString;
using piranha::IrVisibility;

/// Builds a token from either a bare `(tok "data" 0|1)` or a field wrapper that
/// contains one (`(name (tok "data" 0|1))`).
/// True when the form is a `(tok ...)` wrapper rather than a nested value.
static bool isToken(const sx::Node &form) {
    return form.isList && !form.items.empty() && !form.items[0].isList
        && form.items[0].atom == "tok";
}

static IrTokenInfo_string buildToken(const sx::Node &form) {
    const sx::Node &wrapper = form.head() == "tok" ? form : form.items[1];

    IrTokenInfo_string token(wrapper.items[1].atom, 1, 1, 1, 1);
    token.specified = wrapper.flag(2);
    token.empty = !token.specified;

    // `(tok "text" specified line)` when the dump carries lines; the IR
    // round-trip dump does not, and then the default stands.
    if (token.specified) {
        // A specified token carries its source position when the dump has one.
        if (wrapper.items.size() > 3) {
            token.lineStart = token.lineEnd = std::atoi(wrapper.items[3].atom.c_str());
        }
    }
    else {
        // An unspecified token is `IrTokenInfo()`: a span that cannot lower any
        // summary's line. Leaving it at the constructed (1,1) made every node's
        // summary start on line 1 -- `[node] type='test' summary=1..2`.
        token.lineStart = token.colStart = INT_MAX;
        token.lineEnd = token.colEnd = -1;
    }

    return token;
}

static IrValue *buildValue(const sx::Node &form);

static IrNode *buildNode(const sx::Node &form) {
    const sx::Node *type = form.child("type");
    const sx::Node *library = form.child("ns");
    const sx::Node *name = form.child("name");
    const sx::Node *attributes = form.child("attrs");

    auto *list = new IrAttributeList;

    if (attributes != nullptr) {
        for (const sx::Node &entry : attributes->items) {
            if (entry.isList && entry.head() == "attr") {
                const sx::Node &attributeName = entry.items[1];
                IrValue *value = buildValue(entry.items[2]);
                list->addAttribute(
                    attributeName.items[1].atom.empty()
                        ? new IrAttribute(value)
                        : new IrAttribute(buildToken(attributeName), value));
            }
        }
    }

    IrNode *built = new IrNode(buildToken(*type), buildToken(*name), list, buildToken(*library));


    return built;
}

static IrValue *buildValue(const sx::Node &form) {
    const std::string &head = form.head();

    // `(int 42)` or, when the dump carries lines, `(int (tok "42" 1 15) 42)`.
    // The token matters: `IrValueConstant`'s constructor registers it, so the
    // literal's line is folded into every enclosing summary token, which is
    // where error locations come from.
    const bool constantsCarryTokens =
        form.items.size() > 2 && isToken(form.items[1]);
    const int constantBase = constantsCarryTokens ? 2 : 1;
    const int constantLine = constantsCarryTokens ? buildToken(form.items[1]).lineStart : 1;

    if (head == "int") {
        return new IrValueInt(
            IrTokenInfo_int(std::stoi(form.items[constantBase].atom),
                constantLine, constantLine, 1, 1));
    }

    if (head == "float") {
        return new IrValueFloat(
            IrTokenInfo_float(std::stod(form.items[constantBase].atom),
                constantLine, constantLine, 1, 1));
    }

    if (head == "bool") {
        return new IrValueBool(
            IrTokenInfo_bool(form.items[constantBase].atom == "1",
                constantLine, constantLine, 1, 1));
    }

    if (head == "str") {
        return new IrValueString(
            IrTokenInfo_string(form.items[constantBase].atom,
                constantLine, constantLine, 1, 1));
    }

    if (head == "label") {
        return new IrValueLabel(buildToken(form.items[1]));
    }

    if (head == "nref") {
        piranha::T_IrTokenInfo<IrNode *> info;
        info.data = buildNode(form.items[1]);
        return new IrValueNodeRef(info);
    }

    if (head == "bin") {
        const std::string &op = form.items[1].atom;
        // `(bin add (tok "+" 1 26) l r)` when the dump carries lines.
        const bool withToken = isToken(form.items[2]);
        const int valueBase = withToken ? 3 : 2;
        IrBinaryOperator::Operator operation = IrBinaryOperator::Operator::Dot;
        if (op == "add") operation = IrBinaryOperator::Operator::Add;
        else if (op == "sub") operation = IrBinaryOperator::Operator::Sub;
        else if (op == "mul") operation = IrBinaryOperator::Operator::Mul;
        else if (op == "div") operation = IrBinaryOperator::Operator::Div;

        IrBinaryOperator *binary = new IrBinaryOperator(
            operation, buildValue(form.items[valueBase]), buildValue(form.items[valueBase + 1]));

        if (withToken) {
            binary->m_summaryToken = buildToken(form.items[2]);
        }

        return binary;
    }

    if (head == "un") {
        const std::string &op = form.items[1].atom;
        const bool withToken = isToken(form.items[2]);
        const int valueBase = withToken ? 3 : 2;
        IrUnaryOperator::Operator operation = IrUnaryOperator::Operator::Default;
        if (op == "neg") operation = IrUnaryOperator::Operator::NumericNegate;
        else if (op == "not") operation = IrUnaryOperator::Operator::BoolNegate;
        else if (op == "pos") operation = IrUnaryOperator::Operator::Positive;

        IrUnaryOperator *unary =
            new IrUnaryOperator(operation, buildValue(form.items[valueBase]));

        if (withToken) {
            unary->m_summaryToken = buildToken(form.items[2]);
        }

        return unary;
    }

    std::fprintf(stderr, "ir dump: unknown value form '%s'\n", head.c_str());
    std::exit(1);
}

static IrAttributeDefinition *buildPort(const sx::Node &form) {
    const sx::Node *direction = form.child("dir");
    const sx::Node *name = form.child("name");
    const sx::Node *aliasToken = form.child("alias_tok");
    const sx::Node *type = form.child("type");
    const sx::Node *defaultValue = form.child("default");

    // The direction keyword is a registered token of the definition, so it both
    // receives `V0090`/`V0100` and moves the definition's summary token.
    IrTokenInfo_string directionToken = buildToken(*direction);
    const std::string &dir = directionToken.data;

    IrAttributeDefinition::Direction resolved = IrAttributeDefinition::Direction::Input;
    if (dir == "output") resolved = IrAttributeDefinition::Direction::Output;
    else if (dir == "modify") resolved = IrAttributeDefinition::Direction::Modify;
    else if (dir == "toggle") resolved = IrAttributeDefinition::Direction::Toggle;

    auto *definition =
        new IrAttributeDefinition(directionToken, buildToken(*name), resolved);

    if (form.child("alias")->flag(1)) {
        definition->setAlias(true);
        definition->setAliasToken(buildToken(*aliasToken));
    }
    else {
        definition->setAlias(false);
    }

    // `IrAttributeDefinition`'s constructor initialises `m_typeDefinition` and
    // nothing else, so `m_typeInfo` is uninitialised memory unless it is always
    // written. The grammar's action writes it for every port -- a default
    // (unspecified) token when the script wrote no `[type]` -- and a garbage
    // `specified` bit here makes `_resolveDefinitions` look up the empty type
    // name and report `UndefinedNodeType` for ports that have no type at all.
    piranha::IrTokenInfoSet<std::string, 2> info;
    info.data[0] = IrTokenInfo_string();
    info.data[1] = IrTokenInfo_string();

    if (type != nullptr) {
        info.data[0] = buildToken(*type->child("ns"));
        info.data[1] = buildToken(*type->child("nm"));
    }

    definition->setTypeInfo(info);

    // `IrAttributeDefinition` leaves `m_defaultValue` (and `m_isAlias`)
    // uninitialised: the grammar's actions are what set them, so the injection
    // has to set both whether or not the script wrote a value.
    definition->setDefaultValue(
        (defaultValue != nullptr) ? buildValue(defaultValue->items[1]) : nullptr);

    return definition;
}

static void buildDefinition(const sx::Node &form, IrCompilationUnit &unit) {
    auto *definition = new IrNodeDefinition(buildToken(*form.child("name")));

    definition->setIsInline(form.child("inline")->flag(1));

    const std::string &visibility = form.child("vis")->items[1].atom;
    if (visibility == "public") definition->setVisibility(IrVisibility::Public);
    else if (visibility == "private") definition->setVisibility(IrVisibility::Private);
    else definition->setVisibility(IrVisibility::Default);

    if (const sx::Node *builtin = form.child("builtin")) {
        definition->setBuiltinName(buildToken(*builtin));
        definition->setDefinesBuiltin(true);
    }
    else {
        definition->setDefinesBuiltin(false);
    }

    if (const sx::Node *scope = form.child("scope")) {
        definition->setScopeToken(buildToken(*scope));
    }

    auto *ports = new IrAttributeDefinitionList;
    for (const sx::Node &port : form.child("ports")->items) {
        if (port.isList && port.head() == "port") ports->addDefinition(buildPort(port));
    }
    definition->setAttributeDefinitionList(ports);

    if (const sx::Node *body = form.child("body")) {
        auto *list = new IrNodeList;
        for (const sx::Node &node : body->items) {
            if (node.isList && node.head() == "node") list->add(buildNode(node));
        }
        definition->setBody(list);
    }
    else {
        definition->setBody(nullptr);
    }

    // `immediate_node_definition: AUTO specific_node_definition` instantiates
    // the node *before* the statement registers the definition.
    if (form.child("auto")->flag(1)) {
        auto *instance =
            new IrNode(*definition->getNameToken(), definition, new IrAttributeList);
        unit.addNode(instance);
    }

    unit.addNodeDefinition(definition);
}

static IrImportStatement *buildImport(const sx::Node &form) {
    auto *statement = new IrImportStatement(buildToken(*form.child("lib")));

    const std::string &visibility = form.child("vis")->items[1].atom;
    if (visibility == "public") statement->setVisibility(IrVisibility::Public);
    else if (visibility == "private") statement->setVisibility(IrVisibility::Private);
    else statement->setVisibility(IrVisibility::Default);

    if (const sx::Node *shortName = form.child("short")) {
        statement->setShortName(buildToken(*shortName));
    }

    return statement;
}

static IrCompilationUnit *buildUnit(const sx::Node &form) {
    auto *unit = new IrCompilationUnit;
    unit->setPath(piranha::IrPath(form.items[1].atom));

    for (const sx::Node &statement : form.items) {
        if (!statement.isList) continue;

        if (statement.head() == "import") {
            unit->addImportStatement(buildImport(statement));
        }
        else if (statement.head() == "def") {
            buildDefinition(statement, *unit);
        }
        else if (statement.head() == "node") {
            unit->addNode(buildNode(statement));
        }
    }

    return unit;
}

// --------------------------------------------------------------- IR printer

static void printValue(std::string &out, IrValue *value);

static void printToken(std::string &out, const piranha::IrTokenInfo &token, const std::string &data) {
    out += "(tok ";
    sx::writeString(out, data);
    out += token.specified ? " 1)" : " 0)";
}

static void printNode(std::string &out, IrNode *node) {
    out += "(node (type ";
    printToken(out, node->getTypeToken(), node->getType());
    out += ") (ns ";
    printToken(out, node->m_library, node->m_library.data);
    out += ") (name ";
    printToken(out, node->getNameToken(), node->getName());
    out += ") (attrs";

    IrAttributeList *attributes = node->getAttributes();
    if (attributes != nullptr) {
        for (int i = 0; i < attributes->getAttributeCount(); ++i) {
            IrAttribute *attribute = attributes->getAttribute(i);
            out += " (attr ";
            printToken(out, attribute->m_name, attribute->getName());
            out += ' ';
            printValue(out, attribute->getValue());
            out += ')';
        }
    }

    out += "))";
}

static void printValue(std::string &out, IrValue *value) {
    char buffer[64];

    switch (value->getType()) {
        case IrValue::ValueType::ConstantInt:
            out += "(int ";
            out += std::to_string(static_cast<IrValueInt *>(value)->getValue());
            out += ')';
            return;

        case IrValue::ValueType::ConstantFloat:
            std::snprintf(buffer, sizeof(buffer), "%.17g",
                static_cast<IrValueFloat *>(value)->getValue());
            out += "(float ";
            out += buffer;
            out += ')';
            return;

        case IrValue::ValueType::ConstantBool:
            out += static_cast<IrValueBool *>(value)->getValue() ? "(bool 1)" : "(bool 0)";
            return;

        case IrValue::ValueType::ConstantString:
            out += "(str ";
            sx::writeString(out, static_cast<IrValueString *>(value)->getValue());
            out += ')';
            return;

        case IrValue::ValueType::ConstantLabel: {
            // `IrValueConstant::useToken` only registers the token for error
            // reporting (`m_token` stays default-constructed), so the label's
            // own flags are not recoverable. A label is always a scanner token,
            // i.e. always specified -- the dump format relies on that.
            out += "(label ";
            printToken(out, piranha::IrTokenInfo(1, 1, 1, 1),
                static_cast<IrValueLabel *>(value)->getValue());
            out += ')';
            return;
        }

        case IrValue::ValueType::NodeReference:
            out += "(nref ";
            printNode(out, static_cast<IrValueNodeRef *>(value)->getValue());
            out += ')';
            return;

        case IrValue::ValueType::BinaryOperation: {
            auto *binary = static_cast<IrBinaryOperator *>(value);
            const char *name = "dot";
            switch (binary->getOperator()) {
                case IrBinaryOperator::Operator::Add: name = "add"; break;
                case IrBinaryOperator::Operator::Sub: name = "sub"; break;
                case IrBinaryOperator::Operator::Mul: name = "mul"; break;
                case IrBinaryOperator::Operator::Div: name = "div"; break;
                default: break;
            }
            out += "(bin ";
            out += name;
            out += ' ';
            printValue(out, binary->getLeft());
            out += ' ';
            printValue(out, binary->getRight());
            out += ')';
            return;
        }

        case IrValue::ValueType::UnaryOperation: {
            auto *unary = static_cast<IrUnaryOperator *>(value);
            const char *name = "default";
            switch (unary->getOperator()) {
                case IrUnaryOperator::Operator::NumericNegate: name = "neg"; break;
                case IrUnaryOperator::Operator::BoolNegate: name = "not"; break;
                case IrUnaryOperator::Operator::Positive: name = "pos"; break;
                default: break;
            }
            out += "(un ";
            out += name;
            out += ' ';
            printValue(out, unary->getOperand());
            out += ')';
            return;
        }

        default:
            out += "(unknown)";
            return;
    }
}

static void printPort(std::string &out, IrAttributeDefinition *port) {
    const std::string direction =
        port->getDirection() == IrAttributeDefinition::Direction::Input ? "input"
        : port->getDirection() == IrAttributeDefinition::Direction::Output ? "output"
        : port->getDirection() == IrAttributeDefinition::Direction::Modify ? "modify"
        : "toggle";

    out += "(port (dir ";
    printToken(out, *port->getDirectionToken(), direction);
    out += ") (name ";
    printToken(out, *port->getNameToken(), port->getName());
    out += port->isAlias() ? ") (alias 1)" : ") (alias 0)";

    if (const piranha::IrTokenInfo *aliasToken = port->getAliasToken()) {
        out += " (alias_tok ";
        printToken(out, *aliasToken, aliasToken->specified ? "alias" : "");
        out += ')';
    }

    if (port->m_typeInfo.data[0].specified || port->m_typeInfo.data[1].specified) {
        out += " (type (ns ";
        printToken(out, port->m_typeInfo.data[0], port->m_typeInfo.data[0].data);
        out += ") (nm ";
        printToken(out, port->m_typeInfo.data[1], port->m_typeInfo.data[1].data);
        out += "))";
    }

    if (IrValue *defaultValue = port->getDefaultValue()) {
        out += " (default ";
        printValue(out, defaultValue);
        out += ')';
    }

    out += ')';
}

static void printDefinition(std::string &out, IrNodeDefinition *definition, bool isAuto) {
    out += "(def (name ";
    printToken(out, *definition->getNameToken(), definition->getName());
    out += definition->isInline() ? ") (inline 1)" : ") (inline 0)";
    out += " (vis ";
    out += definition->getVisibility() == IrVisibility::Public ? "public"
         : definition->getVisibility() == IrVisibility::Private ? "private"
         : "default";
    out += isAuto ? ") (auto 1)" : ") (auto 0)";

    if (definition->isBuiltin()) {
        out += " (builtin ";
        printToken(out, *definition->getBuiltinNameToken(), definition->getBuiltinName());
        out += ')';
    }

    if (definition->getScopeToken()->specified) {
        out += " (scope ";
        printToken(out, *definition->getScopeToken(), definition->m_scopeToken.data);
        out += ')';
    }

    out += " (ports";
    const IrAttributeDefinitionList *ports = definition->getAttributeDefinitionList();
    if (ports != nullptr) {
        for (int i = 0; i < ports->getDefinitionCount(); ++i) {
            out += ' ';
            printPort(out, ports->getDefinition(i));
        }
    }
    out += ')';

    if (IrNodeList *body = definition->getBody()) {
        out += " (body";
        for (int i = 0; i < body->getItemCount(); ++i) {
            out += ' ';
            printNode(out, body->getItem(i));
        }
        out += ')';
    }

    out += ')';
}

static void printUnit(std::string &out, IrCompilationUnit *unit) {
    out += "(unit ";
    sx::writeString(out, unit->getPath().toString());
    out += '\n';

    for (int i = 0; i < unit->getImportStatementCount(); ++i) {
        IrImportStatement *statement = unit->getImportStatement(i);
        out += "(import (vis ";
        out += statement->getVisibility() == IrVisibility::Public ? "public"
             : statement->getVisibility() == IrVisibility::Private ? "private"
             : "default";
        out += ") (lib ";
        printToken(out, piranha::IrTokenInfo(1, 1, 1, 1), statement->getLibName());
        out += ')';
        if (statement->hasShortName()) {
            out += " (short ";
            printToken(out, piranha::IrTokenInfo(1, 1, 1, 1), statement->getShortName());
            out += ')';
        }
        out += ")\n";
    }

    // `auto node ...` hides its instance: the node the parser adds points back
    // at its definition (`IrNode::getDefinition`), which is the only trace the
    // flag leaves on the IR.
    std::set<IrNodeDefinition *> autoDefinitions;
    for (int i = 0; i < unit->getNodeCount(); ++i) {
        if (IrNodeDefinition *definition = unit->getNode(i)->getDefinition()) {
            autoDefinitions.insert(definition);
        }
    }

    for (int i = 0; i < unit->getNodeDefinitionCount(); ++i) {
        IrNodeDefinition *definition = unit->getNodeDefinition(i);
        out += "  ";
        printDefinition(out, definition, autoDefinitions.count(definition) != 0);
        out += '\n';
    }

    for (int i = 0; i < unit->getNodeCount(); ++i) {
        IrNode *node = unit->getNode(i);
        if (node->getDefinition() != nullptr) continue;

        out += "  ";
        printNode(out, node);
        out += '\n';
    }

    out += ")\n";
}

// ------------------------------------------------------------- compile/run

/// `piranha::Compiler` with the parser replaced by IR injection.
class InjectedCompiler : public piranha::Compiler {
public:
    explicit InjectedCompiler(const piranha::LanguageRules *rules)
        : piranha::Compiler(rules) { /* void */ }

    void addUnit(IrCompilationUnit *unit) {
        m_units.push_back(unit);
    }

    IrCompilationUnit *findUnit(const piranha::IrPath &path) {
        const std::string key = path.toString();
        for (IrCompilationUnit *unit : m_units) {
            if (unit->getPath().toString() == key) return unit;
        }

        // Paths are compared by the original through filesystem equivalence;
        // fall back to a canonical comparison for the injected units.
        std::error_code ec;
        const auto wanted = std::filesystem::weakly_canonical(key, ec);
        if (ec) return nullptr;

        for (IrCompilationUnit *unit : m_units) {
            const auto candidate =
                std::filesystem::weakly_canonical(unit->getPath().toString(), ec);
            if (!ec && candidate == wanted) return unit;
        }

        return nullptr;
    }

    piranha::ErrorList *errors() { return &m_errorList; }
    const piranha::LanguageRules *languageRules() const { return m_rules; }

    void runResolve() { resolve(); }
    void runValidate() { validate(); }
};

static std::string readFile(const std::string &path) {
    std::ifstream stream(path, std::ios::binary);
    if (!stream.good()) {
        std::fprintf(stderr, "cannot open '%s'\n", path.c_str());
        std::exit(1);
    }

    std::string text((std::istreambuf_iterator<char>(stream)), std::istreambuf_iterator<char>());
    return text;
}

struct World {
    piranha::NodeProgram program;
    std::vector<IrCompilationUnit *> units;
    InjectedCompiler *compiler = nullptr;
};

/// Mirrors `Compiler::analyze` for units that already exist as objects.
static IrCompilationUnit *analyze(
    InjectedCompiler &compiler,
    const piranha::IrPath &scriptPath,
    std::map<std::string, IrCompilationUnit *> &units)
{
    // `Compiler::getUnit` compares paths with `std::filesystem::equivalent`, so
    // two spellings of the same file are one unit. Canonicalising the key does
    // the same and keeps a cyclic import graph (objects <-> actions) from
    // growing a `..` chain until the path stops fitting in a syscall.
    std::error_code ec;
    const std::string key =
        std::filesystem::weakly_canonical(scriptPath.toString(), ec).string();

    auto cached = units.find(key);
    if (cached != units.end()) return cached->second;

    IrCompilationUnit *resolved = compiler.findUnit(piranha::IrPath(key));
    if (resolved == nullptr) {
        std::fprintf(stderr, "no IR dumped for '%s'\n", key.c_str());
        std::exit(1);
    }

    units[key] = resolved;

    piranha::IrPath canonical(key);
    piranha::IrPath rootDir("");
    canonical.getParentPath(&rootDir);

    for (int i = 0; i < resolved->getImportStatementCount(); ++i) {
        IrImportStatement *statement = resolved->getImportStatement(i);
        std::string libName = statement->getLibName();
        if (libName.size() < 3 || libName.compare(libName.size() - 3, 3, ".mr") != 0) {
            libName += ".mr";
        }

        piranha::IrPath importPath(libName);
        piranha::IrPath fullImportPath =
            importPath.isAbsolute() ? importPath : rootDir.append(importPath);

        if (!fullImportPath.exists()) {
            piranha::IrPath resolvedPath("");
            if (!compiler.resolvePath(importPath, &resolvedPath)) {
                std::fprintf(stderr, "%s: cannot resolve import '%s'\n",
                    key.c_str(), libName.c_str());
                std::exit(147);
            }
            fullImportPath = resolvedPath;
        }

        IrCompilationUnit *imported = analyze(compiler, fullImportPath, units);
        statement->setUnit(imported);
        resolved->addDependency(imported);
    }

    return resolved;
}

/// The assembled node graph, in a stable textual form.
///
/// `--graph` exists so the Rust port's node generation can be compared against
/// the original's *structure* before any of it executes: containers (one per
/// non-inline node instance), the nodes each holds in insertion order, every
/// port with its channel type, and every input's connection. Node ids are
/// assigned in traversal order, so they are a function of the graph and not of
/// allocation addresses.
///
/// Output is one record per line, fields comma separated:
///
///   G,<containerId>,<name>,<parentId>,<nodeCount>,<childCount>
///   N,<containerId>,<nodeId>,<name>,<builtinName>,<virtual>,<inputCount>,<outputCount>
///   O,<nodeId>,<index>,<name>,<channelType>,<interfaceNodeId>
///   I,<nodeId>,<index>,<name>,<connectionNodeId>,<connectionOutputName>,<dependencyNodeId>
///
/// `-` stands for a null pointer. Port order is the order the node registered
/// them in, which is what `Node::registerInput`/`registerOutput` preserve.
struct GraphDumper {
    std::map<piranha::Node *, int> nodeIds;
    std::map<piranha::NodeContainer *, int> containerIds;
    int nextContainer = 0;
    int nextNode = 0;

    void assign(piranha::NodeContainer *container, int parentId) {
        const int id = nextContainer++;
        containerIds[container] = id;

        for (int i = 0; i < container->getNodeCount(); ++i) {
            nodeIds[container->getNode(i)] = nextNode++;
        }

        for (int i = 0; i < container->getChildCount(); ++i) {
            assign(container->getChild(i), id);
        }
    }

    static std::string idOf(const std::map<piranha::Node *, int> &ids, piranha::Node *node) {
        if (node == nullptr) return "-";
        auto found = ids.find(node);
        if (found == ids.end()) return "?";
        return std::to_string(found->second);
    }

    /// The name the owning node gave this output (`Node::NodeOutputPort::name`),
    /// or empty when the port was registered by reference only. `NodeOutput`'s
    /// own name is a separate field that builtin ports never set.
    static std::string portName(piranha::Node *owner, piranha::NodeOutput *output) {
        if (owner == nullptr || output == nullptr) return "";
        for (int i = 0; i < owner->getOutputCount(); ++i) {
            const piranha::Node::NodeOutputPort *port = owner->getOutput(i);
            if (port->output == output) return port->name;
        }
        return "";
    }

    void dump(piranha::NodeContainer *container, int parentId) {
        const int id = containerIds[container];

        std::printf("G,%d,%s,%d,%d,%d\n", id, container->getName().c_str(), parentId,
            container->getNodeCount(), container->getChildCount());

        // The container's own ports: a node instance's inputs are the container's
        // inputs, and its outputs are output references, so a graph the port
        // builds has to agree on those too.
        for (int j = 0; j < container->getInputCount(); ++j) {
            const piranha::Node::NodeInputPort *port = container->getInput(j);
            std::printf("CI,%d,%d,%s,%d,%d\n", id, j, port->name.c_str(),
                port->modifiesInput ? 1 : 0, port->enableInput ? 1 : 0);
        }

        for (int j = 0; j < container->getOutputReferenceCount(); ++j) {
            const piranha::Node::NodeOutputPortReference *reference =
                container->getOutputReference(j);
            piranha::NodeOutput *target =
                (reference->output != nullptr) ? *reference->output : nullptr;
            std::string targetNode = "-";
            std::string targetPort = "-";
            if (target != nullptr) {
                piranha::Node *owner = target->getParentNode();
                targetNode = idOf(nodeIds, owner);
                targetPort = portName(owner, target);
            }

            std::printf("CO,%d,%d,%s,%s,%s,%s\n", id, j, reference->name.c_str(),
                targetNode.c_str(), targetPort.c_str(),
                idOf(nodeIds, reference->nodeOutput).c_str());
        }

        for (int i = 0; i < container->getNodeCount(); ++i) {
            piranha::Node *node = container->getNode(i);

            std::printf("N,%d,%d,%s,%s,%d,%d,%d\n", id, nodeIds[node], node->getName().c_str(),
                node->getBuiltinName().c_str(), node->isVirtual() ? 1 : 0, node->getInputCount(),
                node->getOutputCount());

            for (int j = 0; j < node->getOutputCount(); ++j) {
                const piranha::Node::NodeOutputPort *port = node->getOutput(j);
                piranha::NodeOutput *output = port->output;
                const piranha::ChannelType *type = (output != nullptr) ? output->getType() : nullptr;

                std::printf("O,%d,%d,%s,%s,%s\n", nodeIds[node], j, port->name.c_str(),
                    (type != nullptr) ? type->getType() : "-",
                    idOf(nodeIds, (output != nullptr) ? output->getInterface() : nullptr).c_str());
            }

            for (int j = 0; j < node->getInputCount(); ++j) {
                const piranha::Node::NodeInputPort *port = node->getInput(j);
                piranha::NodeOutput *connection =
                    (port->input != nullptr) ? *port->input : nullptr;

                std::string connectionNode = "-";
                std::string connectionPort = "-";
                if (connection != nullptr) {
                    piranha::Node *owner = connection->getParentNode();
                    connectionNode = idOf(nodeIds, owner);
                    connectionPort = portName(owner, connection);
                }

                std::printf("I,%d,%d,%s,%s,%s,%s\n", nodeIds[node], j, port->name.c_str(),
                    connectionNode.c_str(), connectionPort.c_str(),
                    idOf(nodeIds, port->dependency).c_str());
            }
        }

        for (int i = 0; i < container->getChildCount(); ++i) {
            dump(container->getChild(i), id);
        }
    }
};

static void dumpGraph(piranha::NodeProgram *program, GraphDumper *dumper) {
    dumper->assign(program->getTopLevelContainer(), -1);
    dumper->dump(program->getTopLevelContainer(), -1);
}

/// The objects the data nodes generate, one block per node.
///
/// A data node is an `ObjectReferenceNode`: its `_evaluate` sets its output to
/// itself and reads its inputs into the node's own fields, and the object is
/// built by `generate(context)` the first time something asks for it. So the
/// node -- not the object -- is where `add_sample` puts the samples, and
/// generation is the only moment the *curve* exists to be compared. Each block
/// is the domain, the range, whether the samples came out ordered, and the
/// curve sampled at a fixed grid across its own domain:
///
///   O,<nodeId>,domain,<x0 bits>,<x1 bits>
///   O,<nodeId>,range,<y0 bits>,<y1 bits>
///   O,<nodeId>,ordered,<0|1>
///   O,<nodeId>,sample,<index>,<x bits>,<y bits>
///
/// Only `function` is here: it is the first of M4's data nodes.
/// A path as a header prints it: relative to the working directory when it is
/// under it. The object holds what `ImpulseResponseNode::generate` resolved --
/// an absolute path, because the units are absolute -- and a fixture that
/// recorded that would not survive a different checkout directory.
static std::string relativePath(const std::string &path) {
    char cwd[4096];
    if (getcwd(cwd, sizeof(cwd)) == nullptr) return path;

    std::string prefix(cwd);
    prefix += '/';
    if (path.size() > prefix.size() && path.compare(0, prefix.size(), prefix) == 0) {
        return path.substr(prefix.size());
    }

    return path;
}

struct ObjectDumper {
    /// How many points of the curve are printed, inclusive of both ends.
    static const int Probes = 16;

    const std::map<piranha::Node *, int> &nodeIds;
    es_script::EngineContext context;

    explicit ObjectDumper(const std::map<piranha::Node *, int> &ids) : nodeIds(ids) {}

    static void emitPair(
        int nodeId, const char *field, double a, double b)
    {
        unsigned long long x, y;
        std::memcpy(&x, &a, sizeof(x));
        std::memcpy(&y, &b, sizeof(y));
        std::printf("O,%d,%s,%016llx,%016llx\n", nodeId, field, x, y);
    }

    /// `O,<nodeId>,sample,<index>,<x bits>,<y bits>`
    static void emitSample(int nodeId, int index, double x, double y) {
        unsigned long long xBits, yBits;
        std::memcpy(&xBits, &x, sizeof(xBits));
        std::memcpy(&yBits, &y, sizeof(yBits));
        std::printf("O,%d,sample,%d,%016llx,%016llx\n", nodeId, index, xBits, yBits);
    }

    void dump(piranha::NodeContainer *container) {
        for (int i = 0; i < container->getNodeCount(); ++i) {
            emitNode(container->getNode(i));
        }

        for (int i = 0; i < container->getChildCount(); ++i) {
            dump(container->getChild(i));
        }
    }

    /// `O,<nodeId>,fuel_<field>,<bits>`
    static void emitScalar(int nodeId, const char *field, double value) {
        unsigned long long bits;
        std::memcpy(&bits, &value, sizeof(bits));
        std::printf("O,%d,%s,%016llx\n", nodeId, field, bits);
    }

    /// The curve, under a tag so one object can carry more than one.
    void emitCurve(int nodeId, const char *tag, Function *function) {
        const std::string prefix(tag);

        double x0, x1;
        function->getDomain(&x0, &x1);
        double y0, y1;
        function->getRange(&y0, &y1);

        emitPair(nodeId, (prefix + "domain").c_str(), x0, x1);
        emitPair(nodeId, (prefix + "range").c_str(), y0, y1);
        std::printf("O,%d,%sordered,%d\n", nodeId, prefix.c_str(),
            function->isOrdered() ? 1 : 0);

        for (int index = 0; index <= Probes; ++index) {
            const double x = x0 + (x1 - x0) * index / (double)Probes;
            std::printf("O,%d,%ssample,%d,%016llx,", nodeId, prefix.c_str(), index,
                bitsOf(x));
            std::printf("%016llx\n", bitsOf(function->sampleTriangle(x)));
        }
    }

    static unsigned long long bitsOf(double value) {
        unsigned long long bits;
        std::memcpy(&bits, &value, sizeof(bits));
        return bits;
    }

    void emitNode(piranha::Node *node) {
        auto found = nodeIds.find(node);
        if (found == nodeIds.end()) return;
        const int nodeId = found->second;

        if (es_script::FunctionNode *functionNode =
                dynamic_cast<es_script::FunctionNode *>(node)) {
            emitCurve(nodeId, "", functionNode->generate(&context));
            return;
        }

        if (es_script::FuelNode *fuelNode = dynamic_cast<es_script::FuelNode *>(node)) {
            Fuel fuel;
            fuelNode->generate(&fuel, &context);

            emitScalar(nodeId, "fuel_molecular_mass", fuel.getMolecularMass());
            emitScalar(nodeId, "fuel_energy_density", fuel.getEnergyDensity());
            emitScalar(nodeId, "fuel_density", fuel.getDensity());
            emitScalar(nodeId, "fuel_molecular_afr", fuel.getMolecularAfr());
            emitScalar(nodeId, "fuel_burning_efficiency_randomness",
                fuel.getBurningEfficiencyRandomness());
            emitScalar(nodeId, "fuel_low_efficiency_attenuation",
                fuel.getLowEfficiencyAttenuation());
            emitScalar(nodeId, "fuel_max_burning_efficiency",
                fuel.getMaxBurningEfficiency());
            emitScalar(nodeId, "fuel_max_turbulence_effect",
                fuel.getMaxTurbulenceEffect());
            emitScalar(nodeId, "fuel_max_dilution_effect",
                fuel.getMaxDilutionEffect());

            // The turbulence curve is the referenced function node's own object, so
            // it is dumped there; `Fuel` keeps it as a pointer with no getter.
            return;
        }

        if (es_script::PistonNode *pistonNode = dynamic_cast<es_script::PistonNode *>(node)) {
            // `generate` wants a bank, a rod and an index, but `Piston::initialize`
            // only copies them: the five numbers it reads are the node's own.
            Piston piston;
            pistonNode->generate(&piston, nullptr, nullptr, 0);

            emitScalar(nodeId, "piston_mass", piston.getMass());
            emitScalar(nodeId, "piston_blowby", piston.getBlowbyK());
            emitScalar(nodeId, "piston_compression_height", piston.getCompressionHeight());
            emitScalar(nodeId, "piston_wrist_pin_position", piston.getWristPinLocation());
            emitScalar(nodeId, "piston_displacement", piston.getDisplacement());
            return;
        }

        if (es_script::ConnectingRodNode *rodNode =
                dynamic_cast<es_script::ConnectingRodNode *>(node)) {
            // The crankshaft and the piston are pointers `initialize` copies, and
            // with no journals on the rod the angle loop does not run.
            ConnectingRod rod;
            rodNode->generate(&rod, nullptr, nullptr, 0);

            emitScalar(nodeId, "rod_mass", rod.getMass());
            emitScalar(nodeId, "rod_moment_of_inertia", rod.getMomentOfInertia());
            emitScalar(nodeId, "rod_center_of_mass", rod.getCenterOfMass());
            emitScalar(nodeId, "rod_length", rod.getLength());
            emitScalar(nodeId, "rod_slave_throw", rod.getSlaveThrow());
            return;
        }

        if (es_script::CrankshaftNode *crankNode =
                dynamic_cast<es_script::CrankshaftNode *>(node)) {
            Crankshaft crankshaft;
            crankNode->generate(&crankshaft, &context);

            emitScalar(nodeId, "crank_throw", crankshaft.getThrow());
            emitScalar(nodeId, "crank_flywheel_mass", crankshaft.getFlywheelMass());
            emitScalar(nodeId, "crank_mass", crankshaft.getMass());
            emitScalar(nodeId, "crank_friction_torque", crankshaft.getFrictionTorque());
            emitScalar(nodeId, "crank_moment_of_inertia", crankshaft.getMomentOfInertia());
            emitScalar(nodeId, "crank_position_x", crankshaft.getPosX());
            emitScalar(nodeId, "crank_position_y", crankshaft.getPosY());
            emitScalar(nodeId, "crank_tdc", crankshaft.getTdc());

            std::printf("O,%d,crank_rod_journals,%d\n", nodeId,
                crankshaft.getRodJournalCount());
            for (int i = 0; i < crankshaft.getRodJournalCount(); ++i) {
                char name[64];
                std::snprintf(name, sizeof(name), "crank_rod_journal_angle");
                std::printf("O,%d,%s,%d,%016llx\n", nodeId, name, i,
                    bitsOf(crankshaft.getRodJournalAngle(i)));
            }

            // `~Crankshaft` asserts the journal array is gone, so an initialized
            // one has to be destroyed before it goes out of scope. (The context
            // keeps the pointer `generate` handed it; nothing in the dump asks for
            // it again.)
            crankshaft.destroy();
            return;
        }

        if (es_script::ImpulseResponseNode *responseNode =
                dynamic_cast<es_script::ImpulseResponseNode *>(node)) {
            // `generate` resolves the filename against the defining unit's
            // directory and reads nothing, so the object is a string and a
            // number; the samples are the audio layer's, and `--wave` reads them.
            ImpulseResponse *response = responseNode->generate(&context);

            std::printf("O,%d,impulse_response_filename,%s\n", nodeId,
                relativePath(response->getFilename()).c_str());
            emitScalar(nodeId, "impulse_response_volume", response->getVolume());
            return;
        }

        if (es_script::CylinderBankNode *bankNode =
                dynamic_cast<es_script::CylinderBankNode *>(node)) {
            // The bank's own numbers stay protected, but its cylinder list and its
            // head are public -- and the list is what `buildEngine` counts.
            const int cylinders = bankNode->getCylinderCount();
            std::printf("O,%d,bank_cylinders,%d\n", nodeId, cylinders);

            for (int i = 0; i < cylinders; ++i) {
                const es_script::CylinderBankNode::Cylinder &cylinder =
                    bankNode->getCylinder(i);

                std::printf("O,%d,bank_cylinder,%d,%s,%s,%s,%s,%s,%016llx,%016llx\n",
                    nodeId, i,
                    GraphDumper::idOf(nodeIds, cylinder.piston).c_str(),
                    GraphDumper::idOf(nodeIds, cylinder.rod).c_str(),
                    GraphDumper::idOf(nodeIds, cylinder.rodJournal).c_str(),
                    GraphDumper::idOf(nodeIds, cylinder.intake).c_str(),
                    GraphDumper::idOf(nodeIds, cylinder.exhaust).c_str(),
                    bitsOf(cylinder.soundAttenuation),
                    bitsOf(cylinder.primaryLength));
            }

            std::printf("O,%d,bank_head,%s\n", nodeId,
                GraphDumper::idOf(nodeIds, bankNode->getCylinderHead()).c_str());
            return;
        }

        if (es_script::VehicleNode *vehicleNode = dynamic_cast<es_script::VehicleNode *>(node)) {
            Vehicle vehicle;
            vehicleNode->generate(&vehicle);

            emitScalar(nodeId, "vehicle_mass", vehicle.getMass());
            emitScalar(nodeId, "vehicle_drag_coefficient", vehicle.getDragCoefficient());
            emitScalar(nodeId, "vehicle_cross_sectional_area", vehicle.getCrossSectionArea());
            emitScalar(nodeId, "vehicle_diff_ratio", vehicle.getDiffRatio());
            emitScalar(nodeId, "vehicle_tire_radius", vehicle.getTireRadius());
            emitScalar(nodeId, "vehicle_rolling_resistance", vehicle.getRollingResistance());
            return;
        }
    }
};

static void dumpObjects(piranha::NodeProgram *program, GraphDumper *dumper) {
    dumper->assign(program->getTopLevelContainer(), -1);
    ObjectDumper objects(dumper->nodeIds);
    objects.dump(program->getTopLevelContainer());

    // `Compiler::Output`'s two drivetrain pointers: whether the script published
    // one, which is what decides between it and the application's fallback.
    //
    // The numbers of a transmission are not records here: `Transmission` and
    // `TransmissionNode` both keep them protected, so the object dump cannot see
    // them without patching the staged header. They are gated instead by the
    // driven run (`DRIVEN` with the clutch engaged), where a wrong ratio or
    // clutch limit moves the engine.
    es_script::Compiler::Output *output = es_script::Compiler::output();
    std::printf("O,0,selected_vehicle,%d\n",
        (output != nullptr && output->vehicle != nullptr) ? 1 : 0);
    std::printf("O,0,selected_transmission,%d\n",
        (output != nullptr && output->transmission != nullptr) ? 1 : 0);
}

/// Every value the built graph can produce, one line per port.
///
/// piranha's value layer is pull-based: operation outputs compute from their
/// input connections and keep nothing, literals copy their data, and the
/// builtin `_evaluate`s are empty. So reading `fullCompute` off each port is
/// the whole of what an evaluation can be observed to do, and it is the same
/// code path the engine pulls values through.
struct ValueDumper {
    const std::map<piranha::Node *, int> &nodeIds;

    explicit ValueDumper(const std::map<piranha::Node *, int> &ids) : nodeIds(ids) {}

    /// A `%g`-formatted float, which is also how a literal names itself.
    static std::string floatText(double value) {
        char buffer[64];
        std::snprintf(buffer, sizeof(buffer), "%g", value);
        return buffer;
    }

    void emit(int nodeId, const std::string &port, piranha::NodeOutput *output) {
        if (output == nullptr) {
            std::printf("V,%d,%s,-,-\n", nodeId, port.c_str());
            return;
        }

        const piranha::ChannelType *type = output->getType();
        if (type == nullptr) {
            std::printf("V,%d,%s,?,?\n", nodeId, port.c_str());
            return;
        }

        const std::string kind = type->getType();
        if (type->isEqual(piranha::FundamentalType::FloatType)) {
            piranha::native_float value;
            output->fullCompute(&value);
            std::printf("V,%d,%s,float,%s\n", nodeId, port.c_str(), floatText(value).c_str());
        }
        else if (type->isEqual(piranha::FundamentalType::IntType)) {
            piranha::native_int value;
            output->fullCompute(&value);
            std::printf("V,%d,%s,int,%d\n", nodeId, port.c_str(), value);
        }
        else if (type->isEqual(piranha::FundamentalType::BoolType)) {
            piranha::native_bool value;
            output->fullCompute(&value);
            std::printf("V,%d,%s,bool,%d\n", nodeId, port.c_str(), (int)value);
        }
        else if (type->isEqual(piranha::FundamentalType::StringType)) {
            piranha::native_string value;
            output->fullCompute(&value);
            std::printf("V,%d,%s,string,%s\n", nodeId, port.c_str(), value.c_str());
        }
        else {
            // Not a fundamental channel: a vector or an engine concept, whose
            // value has no text form. M4 owns those.
            std::printf("V,%d,%s,%s,-\n", nodeId, port.c_str(), kind.c_str());
        }
    }

    void dumpNode(piranha::Node *node) {
        const int id = nodeIds.at(node);

        for (int i = 0; i < node->getOutputCount(); ++i) {
            const piranha::Node::NodeOutputPort *port = node->getOutput(i);
            emit(id, port->name, port->output);
        }

        for (int i = 0; i < node->getOutputReferenceCount(); ++i) {
            const piranha::Node::NodeOutputPortReference *reference =
                node->getOutputReference(i);
            emit(id, reference->name,
                (reference->output != nullptr) ? *reference->output : nullptr);
        }
    }

    void dump(piranha::NodeContainer *container) {
        for (int i = 0; i < container->getNodeCount(); ++i) {
            dumpNode(container->getNode(i));
        }

        for (int i = 0; i < container->getChildCount(); ++i) {
            dump(container->getChild(i));
        }
    }
};

static void dumpValues(piranha::NodeProgram *program,
    const std::map<piranha::Node *, int> &nodeIds)
{
    ValueDumper dumper(nodeIds);
    dumper.dump(program->getTopLevelContainer());
}

static void emitValue(const char *tag, const char *name, double value) {
    unsigned long long bits;
    std::memcpy(&bits, &value, sizeof(bits));
    std::printf("%s,%s,%016llx\n", tag, name, bits);
}

static void emitText(const char *tag, const char *name, const std::string &value) {
    std::printf("%s,%s,%s\n", tag, name, value.c_str());
}

static void emitCount(const char *tag, const char *name, int value) {
    std::printf("%s,%s,%d\n", tag, name, value);
}

/// Everything the script decided about the engine, read back off the finished
/// `Engine` the same way the application reads it.
static void dumpEngine(Engine *engine) {
    emitText("E", "name", engine->getName());
    emitCount("E", "cylinder_banks", engine->getCylinderBankCount());
    emitCount("E", "cylinder_count", engine->getCylinderCount());
    emitCount("E", "crankshaft_count", engine->getCrankshaftCount());
    emitCount("E", "exhaust_system_count", engine->getExhaustSystemCount());
    emitCount("E", "intake_count", engine->getIntakeCount());
    emitValue("E", "displacement", engine->getDisplacement());
    emitValue("E", "redline", engine->getRedline());
    emitValue("E", "starter_torque", engine->getStarterTorque());
    emitValue("E", "starter_speed", engine->getStarterSpeed());
    emitValue("E", "dyno_min_speed", engine->getDynoMinSpeed());
    emitValue("E", "dyno_max_speed", engine->getDynoMaxSpeed());
    emitValue("E", "dyno_hold_step", engine->getDynoHoldStep());
    emitValue("E", "simulation_frequency", engine->getSimulationFrequency());
    emitValue("E", "initial_noise", engine->getInitialNoise());
    emitValue("E", "initial_jitter", engine->getInitialJitter());
    emitValue("E", "initial_high_frequency_gain", engine->getInitialHighFrequencyGain());

    Fuel *fuel = engine->getFuel();
    emitValue("E", "fuel_molecular_mass", fuel->getMolecularMass());
    emitValue("E", "fuel_energy_density", fuel->getEnergyDensity());
    emitValue("E", "fuel_density", fuel->getDensity());
    emitValue("E", "fuel_molecular_afr", fuel->getMolecularAfr());
    emitValue("E", "fuel_max_burning_efficiency", fuel->getMaxBurningEfficiency());
    emitValue("E", "fuel_burning_efficiency_randomness", fuel->getBurningEfficiencyRandomness());
    emitValue("E", "fuel_low_efficiency_attenuation", fuel->getLowEfficiencyAttenuation());
    emitValue("E", "fuel_max_turbulence_effect", fuel->getMaxTurbulenceEffect());
    emitValue("E", "fuel_max_dilution_effect", fuel->getMaxDilutionEffect());

    emitValue("E", "ignition_advance",
        engine->getIgnitionModule()->getTimingAdvance());

    for (int i = 0; i < engine->getCrankshaftCount(); ++i) {
        Crankshaft *crank = engine->getCrankshaft(i);
        char name[64];
        std::snprintf(name, sizeof(name), "crank%d_throw", i);
        emitValue("E", name, crank->getThrow());
        std::snprintf(name, sizeof(name), "crank%d_moment_of_inertia", i);
        emitValue("E", name, crank->getMomentOfInertia());
        std::snprintf(name, sizeof(name), "crank%d_flywheel_mass", i);
        emitValue("E", name, crank->getFlywheelMass());
        std::snprintf(name, sizeof(name), "crank%d_friction_torque", i);
        emitValue("E", name, crank->getFrictionTorque());
        std::snprintf(name, sizeof(name), "crank%d_rod_journals", i);
        emitCount("E", name, crank->getRodJournalCount());
    }

    for (int i = 0; i < engine->getCylinderCount(); ++i) {
        Piston *piston = engine->getPiston(i);
        ConnectingRod *rod = engine->getConnectingRod(i);
        CombustionChamber *chamber = engine->getChamber(i);
        char name[64];

        std::snprintf(name, sizeof(name), "cyl%d_piston_displacement", i);
        emitValue("E", name, piston->getDisplacement());
        std::snprintf(name, sizeof(name), "cyl%d_piston_mass", i);
        emitValue("E", name, piston->getMass());
        std::snprintf(name, sizeof(name), "cyl%d_piston_compression_height", i);
        emitValue("E", name, piston->getCompressionHeight());
        std::snprintf(name, sizeof(name), "cyl%d_piston_wrist_pin", i);
        emitValue("E", name, piston->getWristPinLocation());
        std::snprintf(name, sizeof(name), "cyl%d_piston_blowby_k", i);
        emitValue("E", name, piston->getBlowbyK());

        std::snprintf(name, sizeof(name), "cyl%d_rod_length", i);
        emitValue("E", name, rod->getLength());
        std::snprintf(name, sizeof(name), "cyl%d_rod_mass", i);
        emitValue("E", name, rod->getMass());
        std::snprintf(name, sizeof(name), "cyl%d_rod_moment_of_inertia", i);
        emitValue("E", name, rod->getMomentOfInertia());
        std::snprintf(name, sizeof(name), "cyl%d_rod_center_of_mass", i);
        emitValue("E", name, rod->getCenterOfMass());

        std::snprintf(name, sizeof(name), "cyl%d_chamber_volume", i);
        emitValue("E", name, chamber->getCylinderHead()->getCombustionChamberVolume());
        std::snprintf(name, sizeof(name), "cyl%d_head_intake_runner_volume", i);
        emitValue("E", name, chamber->getCylinderHead()->getIntakeRunnerVolume());
        std::snprintf(name, sizeof(name), "cyl%d_head_intake_runner_area", i);
        emitValue("E", name, chamber->getCylinderHead()->getIntakeRunnerCrossSectionArea());
        std::snprintf(name, sizeof(name), "cyl%d_head_exhaust_runner_volume", i);
        emitValue("E", name, chamber->getCylinderHead()->getExhaustRunnerVolume());
        std::snprintf(name, sizeof(name), "cyl%d_head_exhaust_runner_area", i);
        emitValue("E", name, chamber->getCylinderHead()->getExhaustRunnerCrossSectionArea());
    }

    for (int i = 0; i < engine->getIntakeCount(); ++i) {
        Intake *intake = engine->getIntake(i);
        char name[64];
        std::snprintf(name, sizeof(name), "intake%d_runner_length", i);
        emitValue("E", name, intake->getRunnerLength());
        std::snprintf(name, sizeof(name), "intake%d_plenum_area", i);
        emitValue("E", name, intake->getPlenumCrossSectionArea());
        std::snprintf(name, sizeof(name), "intake%d_velocity_decay", i);
        emitValue("E", name, intake->getVelocityDecay());
    }

    for (int i = 0; i < engine->getExhaustSystemCount(); ++i) {
        ExhaustSystem *exhaust = engine->getExhaustSystem(i);
        char name[64];
        std::snprintf(name, sizeof(name), "exhaust%d_length", i);
        emitValue("E", name, exhaust->getLength());
        std::snprintf(name, sizeof(name), "exhaust%d_primary_tube_length", i);
        emitValue("E", name, exhaust->getPrimaryTubeLength());
        std::snprintf(name, sizeof(name), "exhaust%d_collector_area", i);
        emitValue("E", name, exhaust->getCollectorCrossSectionArea());
        std::snprintf(name, sizeof(name), "exhaust%d_velocity_decay", i);
        emitValue("E", name, exhaust->getVelocityDecay());
        std::snprintf(name, sizeof(name), "exhaust%d_audio_volume", i);
        emitValue("E", name, exhaust->getAudioVolume());

        // The impulse response is a file, not a number, and the application opens
        // it by name; the path is printed relative to the working directory so a
        // recorded header stays portable.
        ImpulseResponse *response = exhaust->getImpulseResponse();
        std::string filename;
        double volume = 1.0;
        if (response != nullptr) {
            filename = relativePath(response->getFilename());
            volume = response->getVolume();
        }
        std::snprintf(name, sizeof(name), "exhaust%d_impulse_response", i);
        emitText("E", name, filename);
        std::snprintf(name, sizeof(name), "exhaust%d_impulse_response_volume", i);
        emitValue("E", name, volume);
    }
}

/// `EngineSimApplication::loadScript`'s drivetrain: the vehicle and transmission
/// the script published, and the application's own only where it published none
/// (one fallback each, not a pair).
static PhysicsSimulator *createEngineSimulator(Engine *engine) {
    es_script::Compiler::Output *output = es_script::Compiler::output();

    Vehicle *vehicle = (output != nullptr) ? output->vehicle : nullptr;
    if (vehicle == nullptr) {
        Vehicle::Parameters vehParams;
        vehParams.mass = units::mass(1597, units::kg);
        vehParams.diffRatio = 3.42;
        vehParams.tireRadius = units::distance(10, units::inch);
        vehParams.dragCoefficient = 0.25;
        vehParams.crossSectionArea =
            units::distance(6.0, units::foot) * units::distance(6.0, units::foot);
        vehParams.rollingResistance = 2000.0;

        vehicle = new Vehicle;
        vehicle->initialize(vehParams);
    }

    Transmission *transmission = (output != nullptr) ? output->transmission : nullptr;
    if (transmission == nullptr) {
        const double gearRatios[] = { 2.97, 2.07, 1.43, 1.00, 0.84, 0.56 };
        Transmission::Parameters tParams;
        tParams.GearCount = 6;
        tParams.GearRatios = gearRatios;
        tParams.MaxClutchTorque = units::torque(1000.0, units::ft_lb);

        transmission = new Transmission;
        transmission->initialize(tParams);
    }

    auto *simulator = static_cast<PhysicsSimulator *>(
        engine->createSimulator(vehicle, transmission));

    engine->calculateDisplacement();
    simulator->setSimulationFrequency(engine->getSimulationFrequency());

    Synthesizer::AudioParameters audioParams = simulator->synthesizer().getAudioParameters();
    audioParams.inputSampleNoise = static_cast<float>(engine->getInitialJitter());
    audioParams.airNoise = static_cast<float>(engine->getInitialNoise());
    audioParams.dF_F_mix = static_cast<float>(engine->getInitialHighFrequencyGain());
    simulator->synthesizer().setAudioParameters(audioParams);

    install_impulse_response(simulator, engine);

    // The application only spins the starter while [S] is held; the harness
    // holds it so the engine actually runs, as `core_reference` does.
    simulator->m_starterMotor.m_enabled = true;

    return simulator;
}

static void loadEngineAndTrace(Engine *engine, int stepCount) {
    PhysicsSimulator *simulator = createEngineSimulator(engine);

    // Optional: drive the engine instead of just cranking it. Both are off by
    // default, so every gate's trace is the one it always was. (`PARITY_FIELDS`,
    // which keeps a subset of the trace, is read in `emit`, the one place every
    // line goes through, so it applies to the samples and the fields alike.)
    TraceOptions options;

    if (const char *throttle = std::getenv("PARITY_THROTTLE")) {
        options.throttle = std::atof(throttle);
    }

    if (const char *frame = std::getenv("PARITY_FRAME_SECONDS")) {
        options.frame_seconds = std::atof(frame);
    }

    if (const char *lift = std::getenv("PARITY_LIFT_SECONDS")) {
        options.lift_seconds = std::atof(lift);
    }

    if (const char *starter = std::getenv("PARITY_STARTER_SECONDS")) {
        options.starter_seconds = std::atof(starter);
    }

    if (const char *dyno = std::getenv("PARITY_DYNO_RPM")) {
        options.dyno_rpm = std::atof(dyno);
    }

    if (const char *ignition = std::getenv("PARITY_IGNITION")) {
        options.ignition = std::atoi(ignition);
    }

    if (const char *clutch = std::getenv("PARITY_CLUTCH")) {
        options.clutch = std::atof(clutch);
    }

    if (const char *gear = std::getenv("PARITY_GEAR")) {
        options.gear = std::atoi(gear);
    }

    dumpEngine(engine);
    traceFrames(simulator, engine, stepCount, options);
}

/// The application's frame loop with the writing taken out: `update`, then the
/// synthesizer's own block, then `readAudioOutput` -- what the program does per
/// frame while it is playing, and nothing else. Reports the wall time so the port
/// can be asked the same question with `engine-sim-cli`.
///
///     bench,<frames>,<samples>,<wall seconds>
static void benchEngine(Engine *engine, int frameCount) {
    PhysicsSimulator *simulator = createEngineSimulator(engine);

    static int16_t audio[4096];
    long long samples = 0;

    const auto start = std::chrono::steady_clock::now();

    // `1/60` of a second a frame, as the application asks for: the simulator runs
    // as many steps as it takes to advance that far, which is what makes it
    // produce a frame's worth of audio. (The traces use a sub-half-timestep `dt`
    // instead, to get *one* step a frame -- deterministic, and no use as a
    // measure of anything.)
    const double frameTime = 1.0 / 60.0;

    // The same stopping rule `engine-sim-cli` uses: `frameCount` frames are
    // `frameCount / 60` seconds, and the run ends once that much audio exists
    // (with the same four-times-the-frames cap against a stalled synthesizer).
    const long long targetSamples = (long long)std::llround(frameCount / 60.0 * 44100.0);
    const int maxFrames = frameCount * 4 + 16;

    int frames = 0;
    for (int frame = 0; frame < maxFrames && samples < targetSamples; ++frame, ++frames) {
        simulator->startFrame(frameTime);
        while (simulator->simulateStep()) { /* run the frame */ }
        simulator->endFrame();

        Synthesizer &syn = simulator->synthesizer();
        const int n = std::min(
            std::max(0, 2000 - (int)syn.m_audioBuffer.size()),
            (int)syn.m_inputChannels[0].data.size());
        for (int i = 0; i < syn.m_inputChannelCount; ++i) {
            syn.m_inputChannels[i].data.read(
                (size_t)n, syn.m_inputChannels[i].transferBuffer);
        }

        renderBlock(syn);

        samples += simulator->readAudioOutput(4096, audio);
    }

    const auto end = std::chrono::steady_clock::now();
    const double wall = std::chrono::duration<double>(end - start).count();

    std::printf("bench,%d,%lld,%.6f\n", frames, samples, wall);
}

/// `IrNodeDefinition::validateBuiltinMappings` compares a `=>` definition's
/// ports against the builtin's *reference node* -- a real `Node` instance,
/// built by `Rule::generateReference` -- so the port list only exists in C++.
/// This dumps it: one row per port, using the same `getInputPortInfo` /
/// `getOutputPortInfo` calls the validator makes, so the table is exactly the
/// answers those two functions give.
///
///     builtin,<builtin>
///     input,<builtin>,<port>,<modifiesInput>,<enableInput>
///     output,<builtin>,<port>,<isAlias>
///     absent,<builtin>
static void dumpBuiltinPorts(piranha::LanguageRules *rules, const std::string &listPath) {
    std::vector<std::string> names;
    {
        std::istringstream stream(readFile(listPath));
        std::string line;
        while (std::getline(stream, line)) {
            if (!line.empty() && line.back() == '\r') line.pop_back();
            if (!line.empty()) names.push_back(line);
        }
    }

    std::sort(names.begin(), names.end());
    names.erase(std::unique(names.begin(), names.end()), names.end());

    std::string out;
    for (const std::string &name : names) {
        const piranha::Node *reference =
            rules->checkBuiltinType(name) ? rules->getReferenceNode(name) : nullptr;

        if (reference == nullptr) {
            out += "absent," + name + "\n";
            continue;
        }

        // A registered builtin whose reference node has no ports at all still
        // has to appear: "the reference has no such port" is what `V0080`/
        // `V0081` report, and it is not the same answer as "not registered".
        out += "builtin," + name + "\n";

        std::set<std::string> inputs;
        for (int i = 0; i < reference->getInputCount(); i++) {
            inputs.insert(reference->getInput(i)->name);
        }

        std::set<std::string> outputs;
        for (int i = 0; i < reference->getOutputCount(); i++) {
            outputs.insert(reference->getOutput(i)->name);
        }

        for (int i = 0; i < reference->getOutputReferenceCount(); i++) {
            outputs.insert(reference->getOutputReference(i)->name);
        }

        for (const std::string &port : inputs) {
            piranha::Node::PortInfo info;
            // A name that came from the port list is always found; the call is
            // what resolves the flags a name-keyed lookup would report.
            reference->getInputPortInfo(port, &info);

            out += "input," + name + "," + port + ","
                + (info.modifiesInput ? "1" : "0") + ","
                + (info.isToggle ? "1" : "0") + "\n";
        }

        for (const std::string &port : outputs) {
            piranha::Node::PortInfo info;
            reference->getOutputPortInfo(port, &info);

            out += "output," + name + "," + port + ","
                + (info.isAlias ? "1" : "0") + "\n";
        }
    }

    std::fwrite(out.data(), 1, out.size(), stdout);
}

int main(int argc, char **argv) {
    // Line-buffer stdout so that a crash in the oracle still shows which record
    // it had reached; a pipe would otherwise swallow everything it had printed.
    std::setvbuf(stdout, nullptr, _IOLBF, 0);

    if (argc < 3) {
        std::fprintf(stderr,
            "usage: script_reference --ir    <dump.txt>\n"
            "       script_reference --check <root.mr> <dump.txt>\n"
            "       script_reference --run   <root.mr> <dump.txt> [steps]\n"
            "       script_reference --resolved <root.mr> <dump.txt>\n"
            "       script_reference --errors <root.mr> <dump.txt>\n"
            "       script_reference --graph   <root.mr> <dump.txt>\n"
            "       script_reference --builtin-ports <names.txt>\n"
            "       script_reference --wave <file.wav>\n");
        return 2;
    }

    const std::string mode = argv[1];

    // `--builtin-ports` reads the language rules only -- no IR, no compiler.
    if (mode == "--builtin-ports") {
        static es_script::LanguageRules builtinPortEsRules;
        static TestRules builtinPortTestRules;

        const char *builtinPortRules = std::getenv("PARITY_RULES");
        const bool builtinPortUseTest =
            (builtinPortRules != nullptr && std::strcmp(builtinPortRules, "test") == 0);

        piranha::LanguageRules *builtinPortLanguageRules = &builtinPortEsRules;
        if (builtinPortUseTest) {
            builtinPortTestRules.initialize();
            builtinPortLanguageRules = &builtinPortTestRules;
        }
        else {
            builtinPortEsRules.initialize();
        }

        dumpBuiltinPorts(builtinPortLanguageRules, argv[2]);
        return 0;
    }

    // `--wave` decodes one file with the same reader the run harness installs, so
    // the port's decoder can be compared with it sample for sample.
    if (mode == "--wave") {
        WaveFile wave;
        if (!wave.open(argv[2])) {
            std::fprintf(stderr, "could not read %s\n", argv[2]);
            return 1;
        }

        std::printf("W,%s,%d,%d,%d,%d,%016llx\n", argv[2], wave.channels,
            wave.sampleRate, wave.bitsPerSample, wave.frames,
            (unsigned long long)wave_hash(wave));
        return 0;
    }

    const std::string dumpPath = (mode == "--ir") ? argv[2] : argv[3];

    const std::string dumpText = readFile(dumpPath);
    sx::Reader reader(dumpText);
    std::vector<sx::Node> forms;
    while (!reader.eof()) {
        forms.push_back(reader.read());
    }

    std::vector<IrCompilationUnit *> units;
    for (const sx::Node &form : forms) {
        if (form.isList && form.head() == "unit") units.push_back(buildUnit(form));
    }

    if (mode == "--ir") {
        std::string out;
        for (IrCompilationUnit *unit : units) printUnit(out, unit);
        std::fwrite(out.data(), 1, out.size(), stdout);
        return 0;
    }

    if ((mode != "--run" && mode != "--bench" && mode != "--check" && mode != "--resolved"
            && mode != "--errors" && mode != "--graph"
            && mode != "--values" && mode != "--execute"
            && mode != "--engine" && mode != "--objects"
            && mode != "--settings" && mode != "--app-state") || argc < 4) {
        std::fprintf(stderr, "unknown mode '%s'\n", mode.c_str());
        return 2;
    }

    const int stepCount = (argc > 4) ? std::atoi(argv[4]) : 200;

    // `es_script::LanguageRules::initialize` registers the built-in node types;
    // `es_script::Compiler::initialize` would do this but also owns the parser.
    // `PARITY_RULES=test` swaps in the rules the original's own test suite uses,
    // whose fixtures live under `piranha/test/sdl/`.
    static es_script::LanguageRules esRules;
    static TestRules testRules;

    const char *rulesChoice = std::getenv("PARITY_RULES");
    const bool useTestRules = (rulesChoice != nullptr && std::strcmp(rulesChoice, "test") == 0);

    piranha::LanguageRules *rules = &esRules;
    if (useTestRules) {
        testRules.initialize();
        rules = &testRules;
    }
    else {
        esRules.initialize();
    }


    auto *compiler = new InjectedCompiler(rules);
    // Same search paths as `es_script::Compiler::initialize`.
    compiler->addSearchPath(piranha::IrPath("../../es/"));
    compiler->addSearchPath(piranha::IrPath("../es/"));
    compiler->addSearchPath(piranha::IrPath("es/"));
    compiler->setFileExtension(".mr");

    piranha::ErrorList errorList;
    for (IrCompilationUnit *unit : units) {
        unit->setRules(rules);
        unit->setErrorList(&errorList);
        // `Compiler::analyze` pushes every unit it parses; the injected units
        // take that place so `resolve()` and `validate()` see the same set.
        compiler->addUnit(unit);
    }

    std::map<std::string, IrCompilationUnit *> analyzed;
    piranha::IrPath rootPath(argv[2]);
    IrCompilationUnit *root = analyze(*compiler, rootPath, analyzed);


    compiler->runResolve();
    compiler->runValidate();

    if (mode == "--errors") {
        // The error catalogue the Rust side has to reproduce, as one
        // `<stage><code>` line per error in discovery order.
        //
        // `PARITY_LINES=1` appends the source line, which is what the test
        // suite asserts (`findError(list, code, 18)`).
        const bool withLines = std::getenv("PARITY_LINES") != nullptr;

        for (int i = 0; i < errorList.getErrorCount(); ++i) {
            const piranha::CompilationError *error = errorList.getCompilationError(i);
            const piranha::ErrorCode_struct &code = error->getErrorCode();

            if (withLines) {
                std::printf("%s%s,%d\n", code.stage.c_str(), code.code.c_str(),
                    error->getErrorLocation()->lineStart);
            }
            else {
                std::printf("%s%s\n", code.stage.c_str(), code.code.c_str());
            }
        }

        return errorList.getErrorCount() > 0 ? 1 : 0;
    }

    if (errorList.getErrorCount() > 0) {
        for (int i = 0; i < errorList.getErrorCount(); ++i) {
            const piranha::CompilationError *error = errorList.getCompilationError(i);
            const piranha::ErrorCode_struct &code = error->getErrorCode();
            std::fprintf(stderr, "error %s%s (line %d): %s\n",
                code.stage.c_str(), code.code.c_str(),
                error->getErrorLocation()->lineStart, code.info.c_str());
        }
        return 1;
    }

    if (mode == "--resolved") {
        // What resolution produced, in analyze order: per unit, each node
        // definition's ports (declared direction/alias, the definition the type
        // resolved to, and the channel type that came out of it), then each
        // unit-level node's attributes and the port each resolved to.
        //
        // This file is the target the Rust resolution and type checking have to
        // reproduce; nothing else records what `resolveDefinitions` +
        // `checkTypes` actually decided.
        auto directionName = [](IrAttributeDefinition *definition) -> const char * {
            switch (definition->getDirection()) {
            case IrAttributeDefinition::Direction::Input: return "input";
            case IrAttributeDefinition::Direction::Output: return "output";
            case IrAttributeDefinition::Direction::Modify: return "modify";
            case IrAttributeDefinition::Direction::Toggle: return "toggle";
            default: return "?";
            }
        };

        auto channelTypeName = [](const piranha::ChannelType *type) -> std::string {
            return (type != nullptr) ? std::string(type->getType()) : std::string("-");
        };

        for (IrCompilationUnit *unit : units) {
            const std::string path = unit->getPath().toString();

            std::printf("U,%s,%d,%d\n", path.c_str(), unit->getNodeCount(),
                unit->getNodeDefinitionCount());

            const int definitionCount = unit->getNodeDefinitionCount();
            for (int d = 0; d < definitionCount; ++d) {
                IrNodeDefinition *definition = unit->getNodeDefinition(d);
                IrAttributeDefinitionList *ports =
                    definition->getAttributeDefinitionList();

                if (ports == nullptr) continue;

                const int portCount = ports->getDefinitionCount();
                for (int p = 0; p < portCount; ++p) {
                    IrAttributeDefinition *port = ports->getDefinition(p);
                    IrNodeDefinition *typeDefinition = port->getTypeDefinition();

                    std::printf("P,%s,%d,%s,%d,%s,%s,%d,%s,%s\n",
                        path.c_str(), d, definition->getName().c_str(),
                        p, port->getName().c_str(), directionName(port),
                        port->isAlias() ? 1 : 0,
                        (typeDefinition != nullptr)
                            ? typeDefinition->getName().c_str() : "-",
                        channelTypeName(port->getImmediateChannelType()).c_str());
                }
            }

            const int nodeCount = unit->getNodeCount();
            for (int i = 0; i < nodeCount; ++i) {
                IrNode *node = unit->getNode(i);
                const std::string symbol = node->getName();
                IrAttributeList *attributes = node->getAttributes();

                if (attributes == nullptr) {
                    std::printf("A,%s,%d,%s,-,-,-\n", path.c_str(), i,
                        symbol.c_str());
                    continue;
                }

                const int attributeCount = attributes->getAttributeCount();
                for (int j = 0; j < attributeCount; ++j) {
                    IrAttribute *attribute = attributes->getAttribute(j);
                    IrAttributeDefinition *resolved =
                        attribute->getAttributeDefinition();

                    std::printf("A,%s,%d,%s,%d,%s,%s,%s\n", path.c_str(), i,
                        symbol.c_str(), j, attribute->getName().c_str(),
                        (resolved != nullptr) ? resolved->getName().c_str() : "-",
                        (resolved != nullptr) ? directionName(resolved) : "-");
                }
            }
        }

        return 0;
    }

    if (mode == "--check") {
        std::printf("OK %s (%d units)\n", argv[2], (int)analyzed.size());
        return 0;
    }

    if (mode == "--graph") {
        piranha::NodeProgram program;
        root->build(&program);
        GraphDumper dumper;
        dumpGraph(&program, &dumper);
        return 0;
    }

    if (mode == "--settings") {
        piranha::NodeProgram program;
        root->build(&program);
        program.initialize();
        if (!program.execute()) {
            std::fprintf(stderr, "script execution failed\n");
            return 1;
        }

        const ApplicationSettings &settings = es_script::Compiler::output()->applicationSettings;
        std::printf("S,start_fullscreen,%d\n", settings.startFullscreen ? 1 : 0);
        std::printf("S,power_units,%s\n", settings.powerUnits.c_str());
        std::printf("S,torque_units,%s\n", settings.torqueUnits.c_str());
        std::printf("S,speed_units,%s\n", settings.speedUnits.c_str());
        std::printf("S,pressure_units,%s\n", settings.pressureUnits.c_str());
        std::printf("S,boost_units,%s\n", settings.boostUnits.c_str());
        std::printf("S,color_background,%d\n", settings.colorBackground);
        std::printf("S,color_foreground,%d\n", settings.colorForeground);
        std::printf("S,color_shadow,%d\n", settings.colorShadow);
        std::printf("S,color_highlight1,%d\n", settings.colorHighlight1);
        std::printf("S,color_highlight2,%d\n", settings.colorHighlight2);
        std::printf("S,color_pink,%d\n", settings.colorPink);
        std::printf("S,color_red,%d\n", settings.colorRed);
        std::printf("S,color_orange,%d\n", settings.colorOrange);
        std::printf("S,color_yellow,%d\n", settings.colorYellow);
        std::printf("S,color_blue,%d\n", settings.colorBlue);
        std::printf("S,color_green,%d\n", settings.colorGreen);
        return 0;
    }

    // One layer above `--settings`: `configure()` as the application would run
    // it. `EngineSimApplication::configure` (src/engine_sim_application.cpp:543)
    // converts each colour with `ysColor::srgbiToLinear`, whose transcription is
    // in `yds_color_transcript.h` -- the same one `shell_reference.cpp` uses.
    // The port's `Configuration::from_settings` has to produce these lines.
    if (mode == "--app-state") {
        piranha::NodeProgram program;
        root->build(&program);
        program.initialize();
        if (!program.execute()) {
            std::fprintf(stderr, "script execution failed\n");
            return 1;
        }

        const ApplicationSettings &settings = es_script::Compiler::output()->applicationSettings;

        std::printf("start_fullscreen\t%d\n", settings.startFullscreen ? 1 : 0);
        std::printf("power_units\t%s\n", settings.powerUnits.c_str());
        std::printf("torque_units\t%s\n", settings.torqueUnits.c_str());
        std::printf("speed_units\t%s\n", settings.speedUnits.c_str());
        std::printf("pressure_units\t%s\n", settings.pressureUnits.c_str());
        std::printf("boost_units\t%s\n", settings.boostUnits.c_str());

        // `configure()`'s order, and only the colours: the unit strings are the
        // settings' own, which is what the port copies.
        const yds_color::Binding colors[] = {
            { "background", settings.colorBackground },
            { "foreground", settings.colorForeground },
            { "shadow", settings.colorShadow },
            { "highlight1", settings.colorHighlight1 },
            { "highlight2", settings.colorHighlight2 },
            { "pink", settings.colorPink },
            { "red", settings.colorRed },
            { "orange", settings.colorOrange },
            { "yellow", settings.colorYellow },
            { "blue", settings.colorBlue },
            { "green", settings.colorGreen },
        };

        for (const yds_color::Binding &color : colors) {
            const yds_color::Vec4 linear = yds_color::srgbiToLinear((unsigned int)color.rgb);
            std::printf("color_%s\t%08x %08x %08x %08x\n", color.name,
                        yds_color::bits(linear.x), yds_color::bits(linear.y),
                        yds_color::bits(linear.z), yds_color::bits(linear.w));
        }

        return 0;
    }

    if (mode == "--objects") {
        piranha::NodeProgram program;
        root->build(&program);
        program.initialize();
        if (!program.execute()) {
            std::fprintf(stderr, "script execution failed\n");
            return 1;
        }

        GraphDumper dumper;
        dumpObjects(&program, &dumper);
        return 0;
    }

    if (mode == "--engine") {
        piranha::NodeProgram program;
        root->build(&program);
        program.initialize();
        if (!program.execute()) {
            std::fprintf(stderr, "script execution failed\n");
            return 1;
        }

        Engine *engine = es_script::Compiler::output()->engine;
        if (engine == nullptr) {
            std::fprintf(stderr, "the script did not create an engine\n");
            return 1;
        }

        // The application computes the displacement once the engine's objects
        // exist -- `EngineSimApplication::loadSimulation`, after
        // `createObjects`. Without this call the field is still at its default
        // and the header reports a 0 no application would ever show, which is
        // how the port's `--engine` dump came to disagree with this one on that
        // single line. Calling it is not editing the original's arithmetic: it
        // is asking the original the question the application asks.
        engine->calculateDisplacement();

        dumpEngine(engine);
        return 0;
    }

    if (mode == "--execute") {
        piranha::NodeProgram program;
        root->build(&program);
        program.initialize();

        // `NodeProgram::optimize` is what the application never calls -- it folds
        // constant operands into literals and prunes actionless nodes nothing
        // reads. `PARITY_OPTIMIZE=1` runs it so the gate can measure whether it
        // changes anything a run writes, which is what decides whether the port
        // has to have it at all.
        if (std::getenv("PARITY_OPTIMIZE") != nullptr) {
            program.optimize();
        }

        if (!program.execute()) {
            std::fprintf(stderr, "runtime error: %s\n",
                program.getRuntimeError().c_str());
            return 1;
        }

        return 0;
    }

    if (mode == "--values") {
        piranha::NodeProgram program;
        root->build(&program);
        program.initialize();
        if (!program.execute()) {
            std::fprintf(stderr, "script execution failed\n");
            return 1;
        }

        GraphDumper dumper;
        dumper.assign(program.getTopLevelContainer(), -1);
        dumpValues(&program, dumper.nodeIds);
        return 0;
    }

    piranha::NodeProgram program;
    root->build(&program);
    program.initialize();
    if (!program.execute()) {
        std::fprintf(stderr, "script execution failed\n");
        return 1;
    }

    Engine *engine = es_script::Compiler::output()->engine;
    if (engine == nullptr) {
        std::fprintf(stderr, "the script did not create an engine\n");
        return 1;
    }

    if (mode == "--bench") {
        benchEngine(engine, stepCount > 0 ? stepCount : 120);
        return 0;
    }

    std::printf("-- engine --\n");
    loadEngineAndTrace(engine, stepCount);

    return 0;
}
