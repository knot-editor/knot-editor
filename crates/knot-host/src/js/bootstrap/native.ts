export const nativeBindings = globalThis.__knotNativeBindings as NativeBindings;
delete (globalThis as { __knotNativeBindings?: NativeBindings }).__knotNativeBindings;

export const platform = nativeBindings.platform;
export const homeUri = nativeBindings.homeUri;
