import Foundation

// Runs against the actual Swift models and Rust library without Apple SDKs.
let library = Library.demo
let playlist = try JSONDecoder().decode(Playlist.self, from: Data("""
{"id":"mix","name":"Prueba","is_favorites":false,"playlist_tracks":[
  {"track_id":"demo2","position":2},{"track_id":"demo0","position":0},
  {"track_id":"demo1","position":1}]}
""".utf8))
let songs = playlist.songs(in: library.lookup)
precondition(songs == library.songs)
var q = PlaybackQueue()
q.replace(songs, at: 0)
precondition(q.advance(back: false))
q.update(4)
precondition(q.advance(back: true) && q.index == 1)
q.update(7.5)
let encoded = try JSONEncoder().encode(q.snapshot)
var restored = PlaybackQueue()
let reduced = Library(songs: Array(songs.dropFirst()), playlists: [])
restored.restore(try JSONDecoder().decode(PlaybackQueue.Snapshot.self, from: encoded), from: reduced)
precondition(restored.index == 0 && restored.current == songs[1] && restored.seconds == 7.5)
precondition(restored.advance(back: false) && restored.current == songs[2])
precondition(!restored.advance(back: false))
restored.cycleRepeat()
precondition(restored.advance(back: false) && restored.index == 0)
print("Swift ↔ Rust: orden, avance, retroceso, restauración y repetición correctos")
