{-# LANGUAGE OverloadedStrings #-}

-- | Loads configurations written in Darl, JSON, TOML, YAML, or KDL, checks
-- them against a Darl schema, and returns them as aeson values with defaults
-- filled in. It calls the darl C library, linked as @-ldarl@.
--
-- > result <- loadFile defaultOptions { schema = Just (SchemaPath "app.schema.darl") } "app.toml"
-- > case result of
-- >   Right config -> print config
-- >   Left refused -> mapM_ (print . diagnosticCode) (errorDiagnostics refused)
module Darl
  ( -- * Loading
    loadFile
  , loadText
  , loadFileAs
  , loadTextAs
  , version
    -- * Options
  , Options (..)
  , defaultOptions
  , Schema (..)
    -- * Errors
  , DarlError (..)
  , Diagnostic (..)
  , Label (..)
  ) where

import Control.Exception (Exception, bracket)
import Data.Aeson
  ( FromJSON (..)
  , Result (..)
  , Value
  , eitherDecodeStrict
  , encode
  , fromJSON
  , object
  , withObject
  , (.!=)
  , (.:)
  , (.:?)
  , (.=)
  )
import Data.Aeson.Types (Pair)
import qualified Data.ByteString as ByteString
import qualified Data.ByteString.Lazy as LazyByteString
import Data.Map.Strict (Map)
import qualified Data.Map.Strict as Map
import Data.Maybe (catMaybes)
import Data.Text (Text)
import qualified Data.Text as Text
import Foreign.C.String (CString, peekCString)

foreign import ccall safe "darl_load" c_darl_load :: CString -> IO CString

foreign import ccall unsafe "darl_free" c_darl_free :: CString -> IO ()

foreign import ccall unsafe "darl_version" c_darl_version :: IO CString

-- | Where the schema comes from. Without one, the configuration's
-- @#:schema@ line or its own types are the schema.
data Schema
  = -- | A schema file.
    SchemaPath FilePath
  | -- | A schema held as text, with the name diagnostics show for it.
    SchemaText Text (Maybe Text)
  deriving (Eq, Show)

-- | What a load asks for beyond the configuration itself.
data Options = Options
  { schema :: Maybe Schema
  , bindings :: Map Text Value
  -- ^ Values for @${NAME}@ holes; a string stays a string.
  , env :: Bool
  -- ^ Read the environment variables the schema claims.
  , template :: Bool
  -- ^ Read @${...}@ in JSON, TOML, YAML, and KDL strings as holes.
  , textFormat :: Maybe Text
  -- ^ For 'loadText': @darl@, @json@, @toml@, @yaml@, or @kdl@.
  , textName :: Maybe Text
  -- ^ For 'loadText': what diagnostics show for the text.
  , onWarning :: Diagnostic -> IO ()
  -- ^ Called with each warning of a configuration Darl accepted.
  }

-- | No schema, no bindings, and warnings ignored.
defaultOptions :: Options
defaultOptions =
  Options
    { schema = Nothing
    , bindings = Map.empty
    , env = False
    , template = False
    , textFormat = Nothing
    , textName = Nothing
    , onWarning = const (pure ())
    }

-- | A place a 'Diagnostic' points at, with lines and columns counted from 1.
data Label = Label
  { labelFile :: Text
  , labelLine :: Int
  , labelColumn :: Int
  , labelEndLine :: Int
  , labelEndColumn :: Int
  , labelMessage :: Maybe Text
  }
  deriving (Eq, Show)

instance FromJSON Label where
  parseJSON = withObject "Label" $ \o ->
    Label
      <$> o .: "file"
      <*> o .: "line"
      <*> o .: "column"
      <*> o .: "end_line"
      <*> o .: "end_column"
      <*> o .:? "message"

-- | One problem Darl found, pointing at the lines it is about.
data Diagnostic = Diagnostic
  { diagnosticSeverity :: Text
  , diagnosticCode :: Text
  , diagnosticName :: Text
  , diagnosticMessage :: Text
  , diagnosticNotes :: [Text]
  , diagnosticLabels :: [Label]
  }
  deriving (Eq, Show)

instance FromJSON Diagnostic where
  parseJSON = withObject "Diagnostic" $ \o ->
    Diagnostic
      <$> o .: "severity"
      <*> o .: "code"
      <*> o .: "name"
      <*> o .: "message"
      <*> o .:? "notes" .!= []
      <*> o .:? "labels" .!= []

-- | A configuration Darl refused, or a request it could not carry out. The
-- message is the diagnostics as text, as the darl command prints them.
data DarlError = DarlError
  { errorMessage :: Text
  , errorDiagnostics :: [Diagnostic]
  }
  deriving (Eq, Show)

instance Exception DarlError

-- | The result darl_load returns.
data Outcome = Accepted Value [Diagnostic] | Refused DarlError

instance FromJSON Outcome where
  parseJSON = withObject "Result" $ \o -> do
    ok <- o .: "ok"
    if ok
      then Accepted <$> o .: "value" <*> o .:? "warnings" .!= []
      else Refused <$> (DarlError <$> o .: "error" <*> o .:? "diagnostics" .!= [])

-- | Loads the configuration file at the path, in the format its extension
-- names.
loadFile :: Options -> FilePath -> IO (Either DarlError Value)
loadFile options path = request options ["path" .= path]

-- | Loads a configuration held as text, in 'textFormat', else the format
-- 'textName' names, else Darl.
loadText :: Options -> Text -> IO (Either DarlError Value)
loadText options text =
  request options $
    ("text" .= text)
      : catMaybes [("format" .=) <$> textFormat options, ("name" .=) <$> textName options]

-- | 'loadFile', decoding the configuration with its 'FromJSON' instance.
loadFileAs :: FromJSON a => Options -> FilePath -> IO (Either DarlError a)
loadFileAs options path = (>>= decodeValue) <$> loadFile options path

-- | 'loadText', decoding the configuration with its 'FromJSON' instance.
loadTextAs :: FromJSON a => Options -> Text -> IO (Either DarlError a)
loadTextAs options text = (>>= decodeValue) <$> loadText options text

-- | The darl library's version, such as @0.1.0@.
version :: IO Text
version = Text.pack <$> (c_darl_version >>= peekCString)

decodeValue :: FromJSON a => Value -> Either DarlError a
decodeValue value = case fromJSON value of
  Success decoded -> Right decoded
  Error reason -> Left (DarlError (Text.pack reason) [])

request :: Options -> [Pair] -> IO (Either DarlError Value)
request options config = do
  answer <- call (LazyByteString.toStrict (encode (object body)))
  case eitherDecodeStrict answer of
    Left reason -> pure (Left (DarlError (Text.pack reason) []))
    Right (Refused refused) -> pure (Left refused)
    Right (Accepted value warnings) -> do
      mapM_ (onWarning options) warnings
      pure (Right value)
 where
  body =
    ("config" .= object config)
      : catMaybes
        [ ("schema" .=) . schemaSource <$> schema options
        , if Map.null (bindings options) then Nothing else Just ("bindings" .= bindings options)
        , if env options then Just ("env" .= True) else Nothing
        , if template options then Just ("template" .= True) else Nothing
        ]

schemaSource :: Schema -> Value
schemaSource (SchemaPath path) = object ["path" .= path]
schemaSource (SchemaText text name) =
  object (("text" .= text) : catMaybes [("name" .=) <$> name])

-- | Passes the JSON request to the C library and returns its result.
call :: ByteString.ByteString -> IO ByteString.ByteString
call body =
  ByteString.useAsCString body $ \requestText ->
    bracket (c_darl_load requestText) c_darl_free ByteString.packCString
