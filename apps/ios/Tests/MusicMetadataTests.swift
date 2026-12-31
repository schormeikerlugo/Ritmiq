import XCTest
@testable import Ritmiq

final class MusicMetadataTests: XCTestCase {
    func testArtistGroupsAndManualCover() throws {
        let a = Song(id: "a", title: "Luz", artist: "Belanova - Topic",
                     cover_url: "https://i.ytimg.com/vi/a/hqdefault.jpg", yt_id: "a", duration_seconds: 200)
        let b = Song(id: "b", title: "Luz (En vivo)", artist: "BELANOVAVEVO",
                     cover_url: "https://example.org/manual.jpg", yt_id: "b", duration_seconds: 220)
        let library = Library(songs: [a,b], playlists: [])
        XCTAssertEqual(library.songsBy("belanova").map(\.id), ["a","b"])
        XCTAssertTrue(library.songsBy("Bela").isEmpty)
        let art = MusicArtwork(title: "Luz", artist: "Belanova", cover: "https://example.org/album", portrait: "https://example.org/photo")
        XCTAssertEqual(art.decorate(a).artwork, art.cover)
        XCTAssertEqual(art.decorate(b).artwork, b.cover_url)
        XCTAssertEqual(art.decorate(a).portrait, art.portrait)
        XCTAssertNil(MusicArtwork(title: "Luz", artist: "Karaoke", cover: "bad", portrait: "bad").decorate(a).portrait)
    }

    func testEditingKeepsIdentityPositionOrderAndRepeat() throws {
        let original = Library.demo.songs
        let changed = Song(id: original[1].id, title: "Otro título", artist: "Grupo",
                           cover_url: nil, yt_id: nil, duration_seconds: 16, demoFile: original[1].demoFile)
        var q = PlaybackQueue()
        q.replace(original, at: 1)
        q.update(9.25)
        q.cycleRepeat()
        let before = q.snapshot
        q.reconcile(Library(songs: [changed], playlists: []))
        XCTAssertEqual(q.current?.title, "Otro título")
        XCTAssertEqual(q.snapshot.ids, before.ids)
        XCTAssertEqual(q.snapshot.mode, before.mode)
        XCTAssertEqual(q.seconds, 9.25)
        XCTAssertNotEqual(changed.lyricKey, original[1].lyricKey)
    }

    func testReviewAndLegacySong() throws {
        let raw = Data(#"{"id":"x","title":"Luz","artist":"Sol"}"#.utf8)
        let song = try JSONDecoder().decode(Song.self, from: raw)
        XCTAssertNil(song.metadata_edited)
        var draft = MetadataDraft(song)
        XCTAssertFalse(draft.changed(song))
        draft.title = "    "
        XCTAssertFalse(draft.valid)
        let preview = Data(#"{"total":1,"matched":0,"protected":0,"unknown":0,"inbox":[],"changes":[{"id":"x","updated_at":"v1","title":"Sol - Luz","artist":"Sol","proposed":"Luz","performer":"Sol","kind":"safe"}]}"#.utf8)
        let review = try JSONDecoder().decode(MusicAnalysis.self, from: preview)
        XCTAssertEqual(review.changes.first?.payload["updated_at"] as? String, "v1")
    }
}
