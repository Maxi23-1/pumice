// Moments of the start, for the benchmark (see src-tauri/src/marks.rs).
export const marks: Record<string, number> = { opened: performance.timeOrigin };
export const mark = (name: string) => void (marks[name] = Date.now());
mark("script");
