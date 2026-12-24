import type { Picture } from "./shared/prompts";

/** What a turn starts with for the fake to give pictures back: two files read, a screenshot. */
export const SHOW_PICTURES = "Show your pictures";

/** What a turn starts with for the fake to draw a picture in a file and show it in its answer. */
export const DRAW_PICTURE = "Draw me a picture";

/** The pictures the fake's tools give back, each a card on a ground, by the file it's read from. */
export const PICTURES: readonly { readonly file: string; readonly picture: Picture }[] = [
  {
    file: "ledger-before.png",
    picture: {
      mime: "image/png",
      data: "iVBORw0KGgoAAAANSUhEUgAAAeAAAAEsCAMAAAAsIJBoAAAABlBMVEUmRnjwxFqcRqMOAAABi0lEQVR42u3R"
        + "MQEAAAgDoNm/tP8OLQAVSAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAoA0XwYIFCxYsWLBg"
        + "wYIFC0awYMGCBQsWLFiwYMGCESxYsGDBggULFixYsGDBghEsWLBgwYIFCxYsWLBgBAsWLFiwYMGCBQsWLFiw"
        + "YMGCBQsWLFiwYMGCBQsWjGDBggULFixYsGDBggUjWLBgwYIFCxYsWLBgwYIFCxYsWLBgwYIFCxYsWLBgBAsW"
        + "LFiwYMGCBQsWLBjBggULFixYsGDBggULFiwYwYIFCxYsWLBgwYIFC0awYMGCBQsWLFiwYMGCHQoWLFiwYMGC"
        + "BQsWLFiwYMEIFixYsGDBggULFixYMIIFCxYsWLBgwYIFCxYsWLBgwYIFCxYsWLBgwYIFC0awYMGCBQsWLFiw"
        + "YMGCESxYsGDBggULFixYsGDBghEsWLBgwYIFCxYsWLBgBAsGAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"
        + "AAAAAAAAAHgsZo2nDJzEZ6sAAAAASUVORK5CYII=",
    },
  },
  {
    file: "ledger-after.png",
    picture: {
      mime: "image/png",
      data: "iVBORw0KGgoAAAANSUhEUgAAAeAAAAEsCAMAAAAsIJBoAAAABlBMVEUYYEjs8O5+hjmgAAABi0lEQVR42u3R"
        + "MQEAAAgDoNm/tP8OLQAVSAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAoA0XwYIFCxYsWLBg"
        + "wYIFC0awYMGCBQsWLFiwYMGCESxYsGDBggULFixYsGDBghEsWLBgwYIFCxYsWLBgBAsWLFiwYMGCBQsWLFiw"
        + "YMGCBQsWLFiwYMGCBQsWjGDBggULFixYsGDBggUjWLBgwYIFCxYsWLBgwYIFCxYsWLBgwYIFCxYsWLBgBAsW"
        + "LFiwYMGCBQsWLBjBggULFixYsGDBggULFiwYwYIFCxYsWLBgwYIFC0awYMGCBQsWLFiwYMGCHQoWLFiwYMGC"
        + "BQsWLFiwYMEIFixYsGDBggULFixYMIIFCxYsWLBgwYIFCxYsWLBgwYIFCxYsWLBgwYIFC0awYMGCBQsWLFiw"
        + "YMGCESxYsGDBggULFixYsGDBghEsWLBgwYIFCxYsWLBgBAsGAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"
        + "AAAAAAAAAHgsZo2nDJzEZ6sAAAAASUVORK5CYII=",
    },
  },
  {
    file: "phone.png",
    picture: {
      mime: "image/png",
      data: "iVBORw0KGgoAAAANSUhEUgAAAPAAAAHgCAMAAACsKhCPAAAABlBMVEV4MEj61shHGSAqAAABNUlEQVR42u3P"
        + "MREAAAgEoLd/aTs46QkNSAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAYql2EhYWFhYWFhYWFhYWFhYWF"
        + "hYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWF"
        + "hYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWF"
        + "hYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWF"
        + "hYWFhYWFhYWFhYWFhYWFhYUvhgEAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAIAvGhgKhYKKkhr1AAAAAElF"
        + "TkSuQmCC",
    },
  },
];
