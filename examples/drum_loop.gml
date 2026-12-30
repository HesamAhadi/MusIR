// Drum beat with transformed loop (MTOM Chapter 4, Section 4.8.6.6)
BPM 120;
page Drums {
  @start: rest 1/4;
  loop @main_beat {
    @kick: C2 1/4 f;
    @hat: C#2 1/8 mf;
    @snare: D2 1/4 f;
    @hat2: C#2 1/8 mf;
    @start -> @kick 1/4;
    @kick => @hat;
    @kick -> @snare 1/4;
    @hat -> @snare 1/8;
    @snare => @hat2;
    @snare -> @kick 1/4;
    @hat2 -> @kick 1/8;
  } repeat 4 transform @variant_beat;

  loop @variant_beat {
    @k: C2 1/4 f;
    @h: C#2 1/16 mf;
    @s: D2 1/4 f;
    @h2: C#2 1/16 mf;
    @k => @h;
    @k -> @s 1/4;
    @h -> @s 1/16;
    @s => @h2;
    @s -> @k 1/4;
    @h2 -> @k 1/16;
  } repeat 2;

  @k -> @end 1/4;
  @end: rest 1/1 dead;
}
