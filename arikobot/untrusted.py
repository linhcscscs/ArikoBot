"""A stranger's sound or video file, rewritten so that the rest of the pipeline can trust it.

python -m arikobot.untrusted IN OUT

ffmpeg decides what a file is by what it contains, and some kinds (playlists, manifests) are lists of other files it then
opens: an "mp4" could make it read anything on this machine. So the header and extension are checked in rust/vtcore, the
container is forced from that, only that one file may be opened, and only the pictures and the sound are copied into a new file.

The owner's own file, picked by its path, is not copied (it may be 20 GB): every ffmpeg that opens it gets opened() instead,
the same kind and the same one file.
"""
import os, subprocess, sys

from . import core


class NotMedia(ValueError):
    code = "UNSUPPORTED_FILE_TYPE"

    def __init__(self):
        super().__init__("Loại file không được hỗ trợ")


# as JobRunner.MediaKind on the server: the name's own kind when the content agrees, else the kind the content is
KINDS = (".mp4", ".mkv", ".webm", ".mov", ".avi", ".m4v", ".m4a", ".wav", ".flac", ".ogg", ".ts", ".aac")
ASF = bytes.fromhex("3026b2758e66cf11a6d900aa0062ce6c")


def start(source):
    """The bytes a file is judged by: its first ones, or the ones after its ID3v2 tag."""
    with open(source, "rb") as f:
        head = f.read(65536)  # an MPEG-TS packet is 188 bytes, an MP3 may start after junk
        # after an ID3v2 tag (words, a cover picture of any size) comes what the file is: rust/vtcore judges the sound itself
        if head[:3] == b"ID3" and len(head) >= 10 and max(head[6:10]) < 0x80:
            sound = 10 + (head[6] << 21 | head[7] << 14 | head[8] << 7 | head[9]) + (10 if head[5] & 0x10 else 0)
            if sound < os.path.getsize(source):
                f.seek(sound)
                head = f.read(65536)
    return head


def wave64(head):
    """A WAV past 4 GB (recorders, ffmpeg -rf64): RF64 or BW64 in place of RIFF, read by ffmpeg's own wav demuxer."""
    return head[:4] in (b"RF64", b"BW64") and head[8:12] == b"WAVE"


def kind(source):
    """The ffmpeg demuxer for a media file by what it holds, whatever it is named; None when it is no media we know."""
    head = start(source)
    for ext in (os.path.splitext(str(source))[1].lower(), *KINDS):
        if ext != ".mp3" and (fmt := core.media_format(head, ext)):
            return fmt
    # two kinds the pages take that rust/vtcore does not name; both start with bytes no list of files can start with
    if head[:4] == b"FLV\x01" and head[5:9] == b"\0\0\0\x09":
        return "flv"
    if head[:16] == ASF:
        return "asf"
    if wave64(head):
        return "wav"
    return core.media_format(head, ".mp3")  # last: its frames are bytes a file of another kind may hold too


def opened(source):
    """ffmpeg's arguments to open a media file as the kind it is and nothing else (JobRunner.MediaInput on the server):
    left to guess, ffmpeg takes a manifest under a video's name for a list of files and opens what it names."""
    fmt = kind(source)
    if not fmt:
        raise NotMedia()
    return ["-protocol_whitelist", "file", "-f", fmt, "-i", str(source)]


def clean(source, target):
    import imageio_ffmpeg
    head, ext = start(source), os.path.splitext(source)[1]
    fmt = core.media_format(head, ext) or ("wav" if ext.lower() == ".wav" and wave64(head) else None)
    if not fmt:
        raise ValueError("unsupported or invalid media file")
    # no time limit: a large file on a slow disk takes long, and the server kills the process tree when the job is cancelled
    subprocess.run([imageio_ffmpeg.get_ffmpeg_exe(), "-nostdin", "-v", "error", "-y", "-protocol_whitelist", "file", "-f", fmt, "-i", source,
                    "-map", "0:V:0?", "-map", "0:a?", "-map_metadata", "-1", "-map_chapters", "-1", "-c", "copy", target],
                   check=True)


if __name__ == "__main__":
    clean(sys.argv[1], sys.argv[2])
