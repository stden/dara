    fn read_part(bytes: &[u8], name: &str) -> String {
        let reader = std::io::Cursor::new(bytes);
        let mut zip = zip::ZipArchive::new(reader).expect("валидный ZIP");
        let mut f = zip
            .by_name(name)
            .unwrap_or_else(|_| panic!("в архиве нет {name}"));
        let mut s = String::new();
        f.read_to_string(&mut s).unwrap();
        s
    }

    fn file_names(bytes: &[u8]) -> Vec<String> {
        let reader = std::io::Cursor::new(bytes);
        let zip = zip::ZipArchive::new(reader).unwrap();
        zip.file_names().map(|name| name.unwrap().into_owned()).collect()
    }

    fn cell(t: &str) -> TableCell {
        TableCell {
            runs: vec![Run::text(t)],
            align: Align::Left,
        }
    }

    fn png_with_size(width: u32, height: u32) -> Vec<u8> {
        let mut png = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR".to_vec();
        png.extend_from_slice(&width.to_be_bytes());
        png.extend_from_slice(&height.to_be_bytes());
        png
    }

    fn grid_col_widths(xml: &str) -> Vec<u32> {
        xml.split("<w:gridCol w:w=\"")
            .skip(1)
            .filter_map(|chunk| chunk.split('"').next()?.parse().ok())
            .collect()
    }

