import { errorCode, workbench } from "knot";
import type { WindowTarget } from "knot";

export function describe(error: unknown): string {
  const code = errorCode(error);
  const message = error instanceof Error ? error.message : undefined;
  if (code !== undefined) {
    return typeof message === "string" && message !== code ? `${code}: ${message}` : code;
  }
  return message ?? String(error);
}

/**
 * Raises a warning notice, in an explicit window when given.
 */
export async function report(message: string, target?: WindowTarget) {
  try {
    await workbench.showNotice({
      title: "Projects",
      message,
      severity: "warning",
      ...(target === undefined ? {} : { target }),
    });
  } catch {
    // A report without a live window is not actionable; the tree still updates.
  }
}
