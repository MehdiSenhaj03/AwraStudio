# VSCO 2 Community Edition

[Brass / Trumpet / susvib](https://github.com/sgossner/VSCO-2-CE/tree/master/Brass/Trumpet/susvib), recorded by Sam Gossner and Simon Dalzell, edited by Elan Hickler / Soundemote. [CC0 1.0](https://github.com/sgossner/VSCO-2-CE/blob/master/LICENSE).

Source files `Sum_SHTrumpet_susvib_*_v2_rr1.wav`. Sharps are written as s. Each file was converted with FFmpeg using `-af silenceremove=start_periods=1:start_threshold=-48dB:start_silence=0.005,highpass=f=60 -ac 1 -ar 32000 -t 3 -f s16le`.
