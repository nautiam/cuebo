Short MP4 files for the `cuebo-media` edit list (`elst`) tests. Every file is generated for this
project, 3 s long. The sound is stereo 48 kHz silence with one 2 ms burst at 4 kHz starting
exactly at frame 48000 (1.000 s); the picture is black at 25 fps with frame 25 white.

- `elst-1024.mp4`: H.264 and AAC by ffmpeg. Its sound track's edit list starts at media time
  1024, the encoder's priming, so a player that reads it hears the burst at 1.000 s.
- `elst-0.mp4`: H.264 by openh264 and AAC by voaacenc, muxed by GStreamer's `mp4mux`, whose
  edit list starts at media time 0: the priming is not recorded, and every player hears it.
- `no-audio.mp4`: the picture of `elst-1024.mp4` with no sound track.

Made with ffmpeg 6.1.1 and GStreamer 1.24.2 (openh264enc warns `cmInitParaError` once and still
writes every frame):

```sh
ffmpeg -y -f lavfi -i "aevalsrc='if(between(n\,48000\,48095)\,0.8*sin(2*PI*4000*(n-48000)/48000)*pow(sin(PI*(n-48000)/96)\,2)\,0)':s=48000:d=3" -ac 2 -c:a pcm_s16le click.wav
ffmpeg -y -f lavfi -i "color=c=black:s=64x48:r=25:d=3,format=yuv420p,drawbox=x=0:y=0:w=iw:h=ih:color=white:t=fill:enable='eq(n,25)'" flash.y4m
ffmpeg -y -f lavfi -i "color=c=black:s=128x96:r=25:d=3,format=yuv420p,drawbox=x=0:y=0:w=iw:h=ih:color=white:t=fill:enable='eq(n,25)'" flash-gst.y4m
ffmpeg -y -i flash.y4m -i click.wav -c:v libx264 -pix_fmt yuv420p -c:a aac -b:a 96k -ar 48000 -map_metadata -1 -fflags +bitexact -flags:v +bitexact -flags:a +bitexact elst-1024.mp4
ffmpeg -y -i flash.y4m -c:v libx264 -pix_fmt yuv420p -map_metadata -1 -fflags +bitexact -flags:v +bitexact no-audio.mp4
gst-launch-1.0 filesrc location=flash-gst.y4m ! y4mdec ! videoconvert ! openh264enc ! h264parse ! mp4mux name=m ! filesink location=elst-0.mp4 filesrc location=click.wav ! wavparse ! audioconvert ! voaacenc bitrate=32000 ! aacparse ! m.
```
