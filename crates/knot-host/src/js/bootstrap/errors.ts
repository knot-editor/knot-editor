type CodedError = Error & { code?: unknown };

export function errorCode(error: unknown): string | undefined {
  const code = typeof error === "object" && error !== null ? (error as CodedError).code : undefined;
  return typeof code === "string" ? code : undefined;
}

const GONE_CODES: readonly (string | undefined)[] = [
  "InvalidTarget", "ViewNotFound", "BufferClosed", "OwnershipDisposed", "Cancelled",
];

export function isGone(error: unknown): boolean {
  return GONE_CODES.includes(errorCode(error));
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
