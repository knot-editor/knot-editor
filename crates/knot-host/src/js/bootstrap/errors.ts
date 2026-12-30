type CodedError = Error & { code?: unknown };

/** The `code` a host error carries, if `error` has one. */
export function errorCode(error: unknown): unknown {
  return typeof error === "object" && error !== null ? (error as CodedError).code : undefined;
}

/** The text of a thrown value, stack included when it has one. */
export function errorStack(error: unknown): string {
  return String((error as { stack?: unknown } | null | undefined)?.stack ?? error);
}

/** The text of a thrown value, message only when it has one. */
export function errorMessage(error: unknown): string {
  return String((error as { message?: unknown } | null | undefined)?.message ?? error);
}

export function hostError(code: string): never {
  const exception: CodedError = new Error(code);
  exception.name = "KnotHostError";
  exception.code = code;
  throw exception;
}
