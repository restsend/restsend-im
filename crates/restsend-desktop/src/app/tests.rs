use super::*;

    #[test]
    fn first_letter_is_safe_for_any_name() {
        assert_eq!(first_letter("林夏"), "林");
        assert_eq!(first_letter("  ada"), "A");
        assert_eq!(first_letter(""), "?");
        assert_eq!(first_letter("   "), "?");
    }

    #[test]
    fn cover_bitmap_crops_center_without_stretching() {
        // 4x1: red, green, blue, white.
        let rgba = [
            255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255,
        ];
        let source = Bitmap::from_rgba(4, 1, rgba).unwrap();
        let covered = cover_bitmap(&source, 2, 1);
        assert_eq!(covered.size(), (2, 1));
        let out = covered.rgba();
        // Central two pixels of a 2:1 target crop keep green and blue.
        assert_eq!(&out[0..4], &[0, 255, 0, 255]);
        assert_eq!(&out[4..8], &[0, 0, 255, 255]);
    }

    #[test]
    fn previews_localise_text_image_voice_and_recall() {
        let mut text = Message {
            id: "m".into(),
            from: Sender::Them,
            sender: Some(l("林夏", "Lin Xia")),
            hue: Hue::Clay,
            time: "10:31".into(),
            kind: MessageKind::Text {
                text: l("你好", "Hello"),
            },
            reactions: Vec::new(),
            quote: None,
            status: None,
        };
        assert_eq!(
            preview_for_message(&text, Lang::Zh).as_deref(),
            Some("你好")
        );
        assert_eq!(
            preview_for_message(&text, Lang::En).as_deref(),
            Some("Hello")
        );
        text.kind = MessageKind::Image(ImageCard {
            caption: L::default(),
            source: ImageSource::Unavailable,
        });
        assert_eq!(
            preview_for_message(&text, Lang::Zh).as_deref(),
            Some("图片")
        );
        text.kind = MessageKind::Voice(VoiceCard {
            duration_secs: 3,
            waveform: vec![],
            source: VoiceSource::Unavailable,
        });
        assert_eq!(
            preview_for_message(&text, Lang::En).as_deref(),
            Some("Voice message")
        );
        text.kind = MessageKind::Recalled;
        text.from = Sender::Me;
        assert_eq!(
            preview_for_message(&text, Lang::Zh).as_deref(),
            Some("你 撤回了一条消息")
        );
        assert_eq!(
            preview_for_message(&text, Lang::En).as_deref(),
            Some("You recalled a message")
        );
        text.kind = MessageKind::Divider {
            label: L::default(),
        };
        assert_eq!(preview_for_message(&text, Lang::Zh), None);
    }
