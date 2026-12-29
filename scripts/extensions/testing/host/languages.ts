// Language registrations.
import type * as Knot from "knot";
import { GRAMMARS } from "./native.js";
import { disposers, hostError, state, type KnotApi } from "./state.js";

function languageInfo(definition: Knot.LanguageDefinition): Knot.LanguageInfo {
  return {
    id: definition.id,
    name: definition.name,
    grammar: definition.grammar,
    fileExtensions: definition.fileExtensions ?? [],
    fileNames: definition.fileNames ?? [],
    interpreters: definition.interpreters ?? [],
  };
}

// Fills pattern lists and optional queries, as `languages.get` returns them.
function registeredLanguage(definition: Knot.LanguageDefinition): Knot.LanguageDefinition {
  return {
    ...definition,
    ...languageInfo(definition),
    queries: {
      highlights: definition.queries.highlights,
      injections: definition.queries.injections ?? "",
      indents: definition.queries.indents ?? "",
    },
  };
}

export const languagesApi: KnotApi["languages"] = {
  // Queries are not compiled; product tests cover InvalidQuery.
  register: async (definition) => {
    if (!GRAMMARS.includes(definition.grammar)) throw hostError("UnknownGrammar");
    state.languages.push(definition);
    return {
      ...disposers(async () => {
        state.languages = state.languages.filter((candidate) => candidate !== definition);
      }),
    };
  },
  associate: async (id, patterns) => {
    const association = { id, patterns };
    state.associations.push(association);
    return {
      ...disposers(async () => {
        state.associations = state.associations.filter((candidate) => candidate !== association);
      }),
    };
  },
  get: async (id) => {
    const definition = [...state.languages].reverse().find((candidate) => candidate.id === id);
    return definition === undefined ? null : registeredLanguage(definition);
  },
  // Matches registered names and extensions; associations are not followed.
  forFile: async (uri) => {
    const name = uri.slice(uri.lastIndexOf("/") + 1);
    const claims = (definition: Knot.LanguageDefinition) =>
      definition.fileNames?.includes(name) === true || definition.fileExtensions?.some((extension) => name.endsWith(`.${extension}`)) === true;
    return [...state.languages].reverse().find(claims)?.id ?? "plaintext";
  },
  // Later registrations win, as in the native registry.
  list: async () => {
    const byId = new Map(state.languages.map((definition) => [definition.id, definition]));
    // Code-unit order, as the native registry sorts IDs, not locale order.
    return [...byId.values()]
      .map(languageInfo)
      .sort((a, b) => (a.id < b.id ? -1 : a.id > b.id ? 1 : 0));
  },
  grammars: async () => GRAMMARS,
};
