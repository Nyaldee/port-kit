//! Le son : la sortie du système, et le décodage d'un morceau (avec les
//! features `vorbis` et `mp3`). Le mixage reste à chaque jeu, qui suit celui de son original.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

/// Ce que la sortie attend : des échantillons entrelacés, à cette fréquence et
/// sur ce nombre de voies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Format {
    pub rate: u32,
    pub channels: usize,
}

/// La sortie ouverte ; le son s'arrête quand on la lâche.
pub struct Output {
    _stream: cpal::Stream,
}

impl Output {
    /// Ouvre la sortie par défaut ; `render` remplit chaque tampon, sur le fil
    /// audio. `None` sans sortie utilisable.
    pub fn open(mut render: impl FnMut(&mut [f32], Format) + Send + 'static) -> Option<Output> {
        let device = cpal::default_host().default_output_device()?;
        let config = device.default_output_config().ok()?.config();
        let format = Format { rate: config.sample_rate.max(1), channels: usize::from(config.channels.max(1)) };
        let stream = device.build_output_stream::<f32, _, _>(config, move |out, _| render(out, format), |_| {}, None).ok()?;
        stream.play().ok()?;
        Some(Output { _stream: stream })
    }
}

/// Un son décodé : échantillons entrelacés (de −1 à 1), nombre de voies,
/// fréquence d'échantillonnage.
pub struct Pcm {
    pub samples: Vec<f32>,
    pub channels: u16,
    pub rate: u32,
}

impl Pcm {
    /// Le nombre d'instants (un échantillon par voie).
    pub fn frames(&self) -> usize {
        self.samples.len() / usize::from(self.channels.max(1))
    }

    /// La gauche et la droite d'un instant (les mêmes pour un son mono).
    fn frame(&self, i: usize) -> (f32, f32) {
        let n = usize::from(self.channels);
        (self.samples[i * n], self.samples[i * n + usize::from(n > 1)])
    }

    /// La gauche et la droite entre deux instants (Hermite cubique), pour
    /// passer à la fréquence de la sortie sans grésillement ; en boucle, la fin
    /// rejoint le début. Le son ne doit pas être vide.
    pub fn at(&self, pos: f64, looped: bool) -> (f32, f32) {
        let n = self.frames() as isize;
        let i = pos as isize;
        let t = (pos - i as f64) as f32;
        let near = |k: isize| self.frame(if looped { (i + k).rem_euclid(n) } else { (i + k).clamp(0, n - 1) } as usize);
        let (p0, p1, p2, p3) = (near(-1), near(0), near(1), near(2));
        let hermite = |a: f32, b: f32, c: f32, d: f32| {
            let (c1, c2, c3) = ((c - a) / 2.0, a - 2.5 * b + 2.0 * c - d / 2.0, (d - a) / 2.0 + 1.5 * (b - c));
            ((c3 * t + c2) * t + c1) * t + b
        };
        (hermite(p0.0, p1.0, p2.0, p3.0), hermite(p0.1, p1.1, p2.1, p3.1))
    }
}

/// Décode un son entier.
#[cfg(any(feature = "vorbis", feature = "mp3"))]
pub fn decode(bytes: Vec<u8>) -> Option<Pcm> {
    use symphonia::core::codecs::CodecParameters;
    use symphonia::core::codecs::audio::AudioDecoderOptions;
    use symphonia::core::formats::probe::Hint;
    use symphonia::core::formats::{FormatOptions, TrackType};
    use symphonia::core::io::MediaSourceStream;
    use symphonia::core::meta::MetadataOptions;

    let source = MediaSourceStream::new(Box::new(std::io::Cursor::new(bytes)), Default::default());
    let mut reader = symphonia::default::get_probe().probe(&Hint::new(), source, FormatOptions::default(), MetadataOptions::default()).ok()?;
    let track = reader.default_track(TrackType::Audio)?;
    let id = track.id;
    let CodecParameters::Audio(params) = track.codec_params.as_ref()? else { return None };
    let mut decoder = symphonia::default::get_codecs().make_audio_decoder(params, &AudioDecoderOptions::default()).ok()?;

    let mut pcm = Pcm { samples: Vec::new(), channels: 0, rate: 0 };
    let mut buffer: Vec<f32> = Vec::new();
    while let Ok(Some(packet)) = reader.next_packet() {
        if packet.track_id != id {
            continue;
        }
        let Ok(decoded) = decoder.decode(&packet) else { continue };
        pcm.rate = decoded.spec().rate();
        pcm.channels = decoded.spec().channels().count() as u16;
        decoded.copy_to_vec_interleaved(&mut buffer);
        pcm.samples.extend_from_slice(&buffer);
    }
    (!pcm.samples.is_empty() && pcm.rate > 0 && pcm.channels > 0).then_some(pcm)
}
