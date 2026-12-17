/** The page's query names the window it is: `?view=video` is the video window. */
export function isVideoWindow(search: string): boolean {
  return new URLSearchParams(search).get("view") === "video";
}
