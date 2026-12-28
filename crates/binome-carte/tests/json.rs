use binome::{Json, objet};

fn relu(texte: &str) -> String {
    Json::lire(texte).unwrap().to_string()
}

#[test]
fn json_is_read_and_written_back() {
    for t in [
        "null",
        "true",
        "false",
        "0",
        "-12.5",
        "[]",
        "{}",
        r#""a b""#,
        r#"{"a":[1,2,{"b":null}],"é":"x\ny\"z\\"}"#,
    ] {
        assert_eq!(relu(t), t);
    }
    assert_eq!(relu(" { \"a\" : [ 1 , 2e2 ] }\n"), r#"{"a":[1,200]}"#);
    assert_eq!(
        relu(r#""\t\r\b\f\/\u00e9\ud83d\ude00""#),
        "\"\\u0009\\u000d\\u0008\\u000c/é😀\""
    );
}

#[test]
fn broken_json_is_refused_with_its_place() {
    for (t, dit) in [
        ("", "à l'octet 0 : une valeur"),
        ("nul", "à l'octet 0 : une valeur"),
        ("[1 2]", "à l'octet 3 : « , » ou « ] »"),
        ("[1,]", "à l'octet 3 : une valeur"),
        ("{\"a\" 1}", "à l'octet 5 : « : »"),
        ("{a:1}", "à l'octet 1 : un texte"),
        ("{\"a\":1", "à l'octet 6 : « , » ou « } »"),
        ("\"ab", "à l'octet 1 : la fin du texte"),
        ("\"", "à l'octet 1 : la fin du texte"),
        ("\"\\", "à l'octet 2 : un échappement connu"),
        ("\"\\x\"", "à l'octet 2 : un échappement connu"),
        ("\"\\u+123\"", "à l'octet 3 : quatre chiffres hexadécimaux"),
        ("\"\\u00é\"", "à l'octet 3 : quatre chiffres hexadécimaux"),
        ("\"\\ud83d\"", "à l'octet 7 : la fin du caractère"),
        ("\"\\ud83d\\u0041\"", "à l'octet 13 : la fin du caractère"),
        ("\"\\udc00\"", "à l'octet 7 : un caractère"),
        ("1 2", "à l'octet 2 : rien d'autre"),
    ] {
        let e = Json::lire(t).unwrap_err();
        assert_eq!(e, format!("JSON invalide {dit} attendu"), "{t}");
    }
}

#[test]
fn depth_is_bounded() {
    let n = |n: usize| format!("{}1{}", "[".repeat(n), "]".repeat(n));
    assert!(Json::lire(&n(100)).is_ok());
    assert!(
        Json::lire(&n(101))
            .unwrap_err()
            .contains("moins de niveaux")
    );
    let o = |n: usize| format!("{}1{}", "{\"a\":".repeat(n), "}".repeat(n));
    assert!(Json::lire(&o(100)).is_ok());
    assert!(Json::lire(&o(101)).is_err());
}

#[test]
fn a_missing_value_is_nothing_rather_than_a_panic() {
    let j = Json::lire(r#"{"a":1,"l":[true,"x"],"a":2}"#).unwrap();
    assert_eq!(j["a"].nombre(), Some(2.0));
    assert!(j["l"][0].vrai() && !j["l"][1].vrai());
    assert_eq!(j["l"][1].texte(), Some("x"));
    assert!(j["l"][2].est_rien() && j["z"]["y"].est_rien() && !j.est_rien());
    assert_eq!((j["l"].nombre(), j["a"].texte()), (None, None));
    assert_eq!((j["a"].liste().len(), j.champs().len()), (0, 3));
}

#[test]
fn values_become_json() {
    let v = objet! {
        "n" => 1u32, "inf" => f64::INFINITY, "l" => vec![1.5f32],
        "o" => Some("x"), "v" => None::<bool>, "t" => String::from("t"),
    };
    assert_eq!(
        v.to_string(),
        r#"{"n":1,"inf":null,"l":[1.5],"o":"x","v":null,"t":"t"}"#
    );
    assert_eq!(Json::from(()), Json::Rien);
}
