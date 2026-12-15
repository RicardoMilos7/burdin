# `mime`

Official MIME media-type, extension lookup, content sniffing, and streaming `multipart/form-data` package for Carrot
(issue #548; `spec/mime.md`).

## Usage

```carrot
use mime

fn main(): Result<()> {
    // Parse and compare media types
    let mt = mime.MediaType.parse("text/html; charset=utf-8")?
    assert_eq(mt.essence().as_str(), "text/html")
    assert_eq(mt.charset().unwrap().as_str(), "utf-8")

    // Extension lookup and content sniffing
    let png = mime.from_extension("png").unwrap()
    assert_eq(png.essence().as_str(), "image/png")

    // Build a multipart/form-data body for http.Request
    let mut writer = mime.MultipartWriter.new()
    writer.field("title", "hello")
    writer.file_bytes("note", "note.txt", "text/plain", "body".as_bytes())
    let content_type = writer.content_type()
    let body = writer.finish()

    // Stream-parse a multipart/form-data body
    let boundary = mime.parse_boundary(content_type.as_str())?
    let mut reader = mime.MultipartReader.new(mime.ByteReader.new(body), boundary.as_str())?
    while let Option.Some(mut part) = reader.next_part()? {
        println("{} ({} bytes)", part.name, part.size)
    }
    Result.Ok(())
}
```
