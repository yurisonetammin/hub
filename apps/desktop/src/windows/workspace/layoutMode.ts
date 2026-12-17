export type LayoutBucket = "wide" | "medium" | "narrow";

export function defaultPanes(width: number) {
  const bucket: LayoutBucket = width >= 1280 ? "wide" : width >= 960 ? "medium" : "narrow";
  return {
    bucket,
    sidebar: bucket !== "narrow",
    inspector: bucket === "wide",
  };
}
