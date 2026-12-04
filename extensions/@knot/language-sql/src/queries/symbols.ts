// Definitions the outline lists: what each CREATE statement creates, named by
// its object reference, so a qualified name reads whole. The name follows the
// statement's keyword, or the `IF NOT EXISTS` after it where the grammar has one.
const OBJECTS: readonly (readonly [node: string, keyword: string, kind: string, ifNotExists?: false])[] = [
  ["create_table", "keyword_table", "table"],
  ["create_view", "keyword_view", "table"],
  ["create_materialized_view", "keyword_view", "table"],
  ["create_sequence", "keyword_sequence", "variable"],
  ["create_type", "keyword_type", "type", false],
  ["create_function", "keyword_function", "function", false],
  ["create_procedure", "keyword_procedure", "function"],
  ["create_trigger", "keyword_trigger", "event"],
];

// Statements naming a bare identifier instead.
const NAMED: readonly (readonly [node: string, kind: string])[] = [
  ["create_schema", "namespace"],
  ["create_database", "module"],
  ["create_role", "object"],
  ["create_extension", "package"],
];

export const sql = String.raw`
${OBJECTS.map(
  ([node, keyword, kind, ifNotExists]) =>
    `(${node} (${keyword}) . (object_reference) @name) @definition.${kind}` +
    (ifNotExists === false
      ? ""
      : `\n(${node} (keyword_exists) . (object_reference) @name) @definition.${kind}`),
).join("\n")}
(create_index column: (identifier) @name) @definition.key
${NAMED.map(
  ([node, kind]) => `(${node} (identifier) @name) @definition.${kind}`,
).join("\n")}
`;
