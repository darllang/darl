{-# LANGUAGE OverloadedStrings #-}

module Main (main) where

import Data.Aeson (Value (..), object, (.=))
import qualified Data.Map.Strict as Map
import Data.Text (Text)
import qualified Data.Text as Text
import Darl
import System.FilePath ((</>))
import System.IO.Temp (withSystemTempDirectory)
import Test.Hspec

schemaText :: Text
schemaText = "port: Int where 1 <= it <= 65535\nmode: enum { fast, safe } = safe\n"

withSchema :: Text -> Options
withSchema text = defaultOptions {schema = Just (SchemaText text Nothing)}

main :: IO ()
main = hspec $ describe "Darl" $ do
  it "fills defaults" $ do
    config <- loadText (withSchema schemaText) {textFormat = Just "json"} "{\"port\": 8080}"
    config `shouldBe` Right (object ["port" .= (8080 :: Int), "mode" .= ("safe" :: Text)])

  it "reports a violation" $ do
    result <- loadText (withSchema schemaText) {textFormat = Just "toml"} "port = 70000\n"
    case result of
      Right value -> expectationFailure ("accepted " <> show value)
      Left refused -> do
        let diagnostic = head (errorDiagnostics refused)
        diagnosticCode diagnostic `shouldBe` "DRL2001"
        labelLine (head (diagnosticLabels diagnostic)) `shouldBe` 1
        Text.unpack (errorMessage refused) `shouldContain` "70000"

  it "follows the schema line of a file" $
    withSystemTempDirectory "darl" $ \dir -> do
      writeFile (dir </> "app.schema.darl") (Text.unpack schemaText)
      let path = dir </> "app.darl"
      writeFile path "#:schema ./app.schema.darl\n\nport = 443\nmode = fast\n"
      config <- loadFile defaultOptions path
      config `shouldBe` Right (object ["port" .= (443 :: Int), "mode" .= ("fast" :: Text)])

  it "keeps the types of bindings" $ do
    let holes = "name: String = ${NAME}\ncount: Int = ${COUNT}\n"
        values = Map.fromList [("NAME", "8" :: Value), ("COUNT", Number 8)]
    config <- loadTextAs (withSchema holes) {textFormat = Just "json", bindings = values} "{}"
    config `shouldBe` Right (Map.fromList [("name", "8"), ("count", Number 8)] :: Map.Map Text Value)

  it "has a version" $ do
    current <- version
    current `shouldNotBe` ""
