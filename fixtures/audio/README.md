Two files here are made from the others for the "no audio" and "damaged" tests:

- `no-frames.wav`: a 44-byte WAV header (stereo, 48 kHz, 16-bit) whose `data` chunk is empty.
- `damaged.m4a`: `tone.m4a` with the payload of its `mdat` box (16017 bytes from offset 44)
  overwritten with zeros, so the AAC track is there but none of its packets decode.

```sh
python3 -c "import struct,sys; sys.stdout.buffer.write(b'RIFF'+struct.pack('<I',36)+b'WAVEfmt '+struct.pack('<IHHIIHH',16,1,2,48000,192000,4,16)+b'data'+struct.pack('<I',0))" > no-frames.wav
python3 -c "import sys; b=bytearray(open('tone.m4a','rb').read()); b[44:36+16025]=bytes(16017); sys.stdout.buffer.write(b)" > damaged.m4a
```
