use sherpa_onnx::{
    OfflineRecognizer, OfflineRecognizerConfig, OnlineRecognizer, OnlineRecognizerConfig,
};
use std::io::{self, Read, Write};

enum Decoder {
    Sense(OfflineRecognizer),
    Zip(OnlineRecognizer),
}

impl Decoder {
    fn load(args: &[String]) -> Option<Self> {
        match args {
            [kind, model, tokens] if kind == "sense" => {
                let mut config = OfflineRecognizerConfig::default();
                let m = &mut config.model_config;
                m.sense_voice.model = Some(model.clone());
                m.sense_voice.language = Some("zh".into());
                m.sense_voice.use_itn = false;
                m.tokens = Some(tokens.clone());
                m.num_threads = 2;
                m.provider = Some("cpu".into());
                config.decoding_method = Some("greedy_search".into());
                OfflineRecognizer::create(&config).map(Self::Sense)
            }
            [kind, encoder, decoder, joiner, tokens] if kind == "zip" => {
                let mut config = OnlineRecognizerConfig::default();
                let m = &mut config.model_config;
                m.transducer.encoder = Some(encoder.clone());
                m.transducer.decoder = Some(decoder.clone());
                m.transducer.joiner = Some(joiner.clone());
                m.tokens = Some(tokens.clone());
                m.num_threads = 2;
                m.provider = Some("cpu".into());
                config.decoding_method = Some("greedy_search".into());
                OnlineRecognizer::create(&config).map(Self::Zip)
            }
            _ => None,
        }
    }

    fn recognize(&self, samples: &[f32]) -> Option<String> {
        match self {
            Self::Sense(model) => {
                let stream = model.create_stream();
                stream.accept_waveform(16000, samples);
                model.decode(&stream);
                Some(stream.get_result()?.text)
            }
            Self::Zip(model) => {
                let stream = model.create_stream();
                stream.accept_waveform(16000, samples);
                stream.accept_waveform(16000, &[0.; 6400]);
                stream.input_finished();
                while model.is_ready(&stream) {
                    model.decode(&stream);
                }
                Some(model.get_result(&stream)?.text)
            }
        }
    }
}

// Only the private stdin/stdout pipe carries audio. A session reuses one model.
fn main() -> io::Result<()> {
    let model = Decoder::load(&std::env::args().skip(1).collect::<Vec<_>>())
        .ok_or_else(|| io::Error::other("invalid model"))?;
    let mut input = io::stdin().lock();
    let mut out = io::stdout().lock();
    writeln!(out, "READY")?;
    out.flush()?;
    loop {
        let mut header = [0; 4];
        if let Err(e) = input.read_exact(&mut header) {
            if e.kind() == io::ErrorKind::UnexpectedEof {
                return Ok(());
            }
            return Err(e);
        }
        let n = u32::from_le_bytes(header) as usize;
        if !(1..=16000 * 30).contains(&n) {
            return Err(io::Error::other("invalid segment size"));
        }
        let mut buf = vec![0; 2 * n];
        input.read_exact(&mut buf)?;
        let samples: Vec<_> = buf
            .chunks_exact(2)
            .map(|b| f32::from(i16::from_le_bytes([b[0], b[1]])) / 32768.)
            .collect();
        serde_json::to_writer(&mut out, &model.recognize(&samples))?;
        writeln!(out)?;
        out.flush()?;
    }
}
