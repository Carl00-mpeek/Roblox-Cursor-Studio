Electron sürümünün (v5.0.0 ve öncesi) paket biçimi kodu. Uygulama artık Rust ile yazıldığı
için bu dosyalar çalıştırılmaz; yalnızca `tests/compat` altındaki uyumluluk testlerinde referans
olarak kullanılır: eski sürümle oluşturulmuş `.rbxcursor` paketlerinin yeni sürümde de
aynen açıldığını (ve tersini) doğrularlar.
