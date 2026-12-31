import { catalogReferences, extractSongs } from "./music-metadata.ts";

Deno.test("Only Music album tracks and descriptive fields survive", () => {
  const song = (type: string) => ({
    musicResponsiveListItemRenderer: {
      flexColumns: [
        {
          musicResponsiveListItemFlexColumnRenderer: {
            text: {
              runs: [{
                text: "Luna",
                navigationEndpoint: {
                  watchEndpoint: {
                    videoId: "demo0000000",
                    watchEndpointMusicSupportedConfigs: {
                      watchEndpointMusicConfig: { musicVideoType: type },
                    },
                  },
                },
              }],
            },
          },
        },
        {
          musicResponsiveListItemFlexColumnRenderer: {
            text: { runs: [{ text: "Atlas" }, { text: "3:07" }] },
          },
        },
      ],
    },
  });
  const songs = extractSongs({
    contents: {
      tabbedSearchResultsRenderer: {
        tabs: [{
          tabRenderer: {
            content: {
              sectionListRenderer: {
                contents: [{
                  musicShelfRenderer: {
                    contents: [
                      song("MUSIC_VIDEO_TYPE_ATV"),
                      song("MUSIC_VIDEO_TYPE_OMV"),
                    ],
                  },
                }],
              },
            },
          },
        }],
      },
    },
  });
  if (
    songs.length !== 1 || songs[0].duration !== 187 || songs[0].title !== "Luna"
  ) throw Error("wrong result");
});

Deno.test("Reference providers use seconds, reject unknown durations, omit media URLs", () => {
  const items = catalogReferences("fixture", {
    results: [
      {
        trackName: "Luna",
        artistName: "Atlas",
        trackTimeMillis: 187200,
        previewUrl: "private",
      },
      { title: "Luna", artist: { name: "Atlas" }, duration: 187 },
      {
        title: "Luna",
        "artist-credit": [{ name: "Atlas" }],
        length: 187000,
        isrcs: ["test"],
      },
      { title: "Luna", artistName: "Atlas" },
    ],
  });
  if (
    items.length !== 3 || items.some((i) => i.seconds !== 187) ||
    JSON.stringify(items).includes("private")
  ) throw Error("bad references");
});
