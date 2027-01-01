use proc_macro::TokenStream;
use quote::{ToTokens, quote};
use syn::{DeriveInput, ItemFn, LitStr, parse_macro_input};

#[proc_macro_attribute]
pub fn host_operation(attribute: TokenStream, item: TokenStream) -> TokenStream {
    let name = parse_macro_input!(attribute as LitStr);
    let function = parse_macro_input!(item as ItemFn);
    expand_operation(name, function)
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

fn expand_operation(name: LitStr, function: ItemFn) -> syn::Result<proc_macro2::TokenStream> {
    expand_handler(name.to_token_stream(), function, None)
}

#[proc_macro_attribute]
pub fn command(attribute: TokenStream, item: TokenStream) -> TokenStream {
    let attribute = proc_macro2::TokenStream::from(attribute);
    let mut function = parse_macro_input!(item as ItemFn);
    let mut declarations = vec![attribute];
    function.attrs.retain(|attr| {
        if attr.path().is_ident("command") {
            if let syn::Meta::List(meta) = &attr.meta {
                declarations.push(meta.tokens.clone());
            }
            false
        } else {
            true
        }
    });
    let result = (|| {
        let mut output = quote! { #function };
        for declaration in declarations {
            let options = syn::parse2::<CommandOptions>(declaration)?;
            let name = options.name.to_token_stream();
            output.extend(expand_handler(name, function.clone(), Some(options))?);
        }
        Ok::<_, syn::Error>(output)
    })();
    result.unwrap_or_else(syn::Error::into_compile_error).into()
}

/// A command's name: a string literal, for which `id` names the constant the
/// declaration defines, or the path of a constant defined elsewhere.
enum CommandName {
    Literal(LitStr),
    Constant(syn::Path),
}

impl ToTokens for CommandName {
    fn to_tokens(&self, tokens: &mut proc_macro2::TokenStream) {
        match self {
            Self::Literal(name) => name.to_tokens(tokens),
            Self::Constant(path) => path.to_tokens(tokens),
        }
    }
}

struct CommandOptions {
    name: CommandName,
    title: LitStr,
    description: Option<LitStr>,
    palette: bool,
    keywords: Vec<LitStr>,
    icon: Option<LitStr>,
    when: Vec<LitStr>,
    /// The constant a literal name defines.
    id: Option<syn::Ident>,
    participant: syn::Ident,
    claim: Option<syn::Path>,
}

impl syn::parse::Parse for CommandOptions {
    fn parse(input: syn::parse::ParseStream) -> syn::Result<Self> {
        let name = if input.peek(LitStr) {
            CommandName::Literal(input.parse()?)
        } else {
            CommandName::Constant(input.parse()?)
        };
        let mut title = None;
        let mut description = None;
        let mut palette = true;
        let mut keywords = Vec::new();
        let mut icon = None;
        let mut when = Vec::new();
        let mut id = None;
        let mut participant = None;
        let mut claim = None;
        while !input.is_empty() {
            input.parse::<syn::Token![,]>()?;
            if input.is_empty() {
                break;
            }
            let key: syn::Ident = input.parse()?;
            input.parse::<syn::Token![=]>()?;
            match key.to_string().as_str() {
                "title" => title = Some(input.parse()?),
                "description" => description = Some(input.parse()?),
                "palette" => palette = input.parse::<syn::LitBool>()?.value,
                "keywords" => {
                    let list;
                    syn::bracketed!(list in input);
                    keywords = list
                        .parse_terminated(<LitStr as syn::parse::Parse>::parse, syn::Token![,])?
                        .into_iter()
                        .collect();
                }
                "icon" => icon = Some(input.parse()?),
                "when" => {
                    let list;
                    syn::bracketed!(list in input);
                    when = list
                        .parse_terminated(<LitStr as syn::parse::Parse>::parse, syn::Token![,])?
                        .into_iter()
                        .collect();
                }
                "id" => id = Some(input.parse()?),
                "participant" => participant = Some(input.parse()?),
                "claim" => claim = Some(input.parse()?),
                _ => {
                    return Err(syn::Error::new_spanned(
                        key,
                        "expected title, description, palette, keywords, icon, when, id, participant, or claim",
                    ));
                }
            }
        }
        Ok(Self {
            title: title.ok_or_else(|| input.error("expected title"))?,
            description,
            palette,
            keywords,
            icon,
            when,
            id: match (&name, id) {
                (CommandName::Literal(_), Some(id)) => Some(id),
                (CommandName::Literal(_), None) => return Err(input.error("expected id")),
                (CommandName::Constant(path), Some(_)) => {
                    return Err(syn::Error::new_spanned(
                        path,
                        "a command named by a constant takes no id",
                    ));
                }
                (CommandName::Constant(_), None) => None,
            },
            participant: participant.ok_or_else(|| input.error("expected participant"))?,
            claim,
            name,
        })
    }
}

fn expand_handler(
    name: proc_macro2::TokenStream,
    function: ItemFn,
    command: Option<CommandOptions>,
) -> syn::Result<proc_macro2::TokenStream> {
    let signature = &function.sig;
    if signature.asyncness.is_none()
        || signature.inputs.len() != 2
        || !signature.generics.params.is_empty()
        || !matches!(signature.safety, syn::Safety::Default)
    {
        return Err(syn::Error::new_spanned(
            signature,
            "handlers must be safe async functions with owned context and arguments, without generics",
        ));
    }
    let types = signature
        .inputs
        .iter()
        .map(|argument| match argument {
            syn::FnArg::Typed(argument) if !matches!(*argument.ty, syn::Type::Reference(_)) => {
                Ok(argument.ty.as_ref())
            }
            _ => Err(syn::Error::new_spanned(
                argument,
                "expected an owned argument",
            )),
        })
        .collect::<syn::Result<Vec<_>>>()?;
    let context = types[0];
    let arguments = types[1];
    let syn::ReturnType::Type(_, result) = &signature.output else {
        return Err(syn::Error::new_spanned(
            signature,
            "expected Result<Success, Error>",
        ));
    };
    let syn::Type::Path(result) = result.as_ref() else {
        return Err(syn::Error::new_spanned(
            result,
            "expected Result<Success, Error>",
        ));
    };
    let segment = result.path.segments.last().unwrap();
    let syn::PathArguments::AngleBracketed(parameters) = &segment.arguments else {
        return Err(syn::Error::new_spanned(
            result,
            "expected Result<Success, Error>",
        ));
    };
    if segment.ident != "Result" || parameters.args.len() != 2 {
        return Err(syn::Error::new_spanned(
            result,
            "expected Result<Success, Error>",
        ));
    }
    let success = &parameters.args[0];
    let error = &parameters.args[1];
    let ident = &signature.ident;
    let conditions = function
        .attrs
        .iter()
        .filter(|attribute| {
            attribute.path().is_ident("cfg") || attribute.path().is_ident("cfg_attr")
        })
        .collect::<Vec<_>>();
    let visibility = &function.vis;
    let (marker, definition, registration, handler_name) = if let Some(options) = command {
        let (marker_name, definition, handler_name) = match (&options.name, &options.id) {
            (CommandName::Literal(_), Some(id)) => (
                id.clone(),
                quote! { #(#conditions)* #visibility const #id: &str = #name; },
                quote! { #id },
            ),
            (CommandName::Constant(path), _) => (
                path.segments.last().unwrap().ident.clone(),
                quote! {},
                name.clone(),
            ),
            (CommandName::Literal(_), None) => unreachable!("parsing requires an id"),
        };
        let title = options.title;
        let description = match options.description {
            Some(description) => quote! { Some(#description) },
            None => quote! { None },
        };
        let palette = options.palette;
        let keywords = options.keywords;
        let icon = match options.icon {
            Some(icon) => quote! { Some(#icon) },
            None => quote! { None },
        };
        let when = options.when;
        let participant = options.participant;
        let marker = quote::format_ident!("__command_{}", marker_name);
        let claim = if let Some(claim) = options.claim {
            quote! { #claim }
        } else {
            quote! { crate::app::commands::declarations::always_claim }
        };
        (
            marker.clone(),
            definition,
            quote! {
                crate::app::commands::declarations::CommandDescriptor::new::<#marker>(
                    crate::app::commands::declarations::NativeCommandMetadata {
                        title: #title,
                        description: #description,
                        palette: #palette,
                        keywords: &[#(#keywords),*],
                        icon: #icon,
                        when: &[#(#when),*],
                    },
                    crate::app::commands::declarations::Participant::#participant, #claim)
            },
            handler_name,
        )
    } else {
        (
            ident.clone(),
            quote! { #function },
            quote! {
                ::knot_protocol::declarations::OperationDescriptor::new::<#ident>()
            },
            quote! { #name },
        )
    };
    Ok(quote! {
        #definition
        #(#conditions)*
        #[allow(non_camel_case_types)]
        #visibility enum #marker {}
        #(#conditions)*
        impl ::knot_protocol::declarations::AsyncHandler for #marker {
            type Context = #context;
            type Arguments = #arguments;
            type Success = #success;
            type Error = #error;
            const NAME: &'static str = #handler_name;
            fn call(context: Self::Context, arguments: Self::Arguments)
                -> ::knot_protocol::declarations::HandlerFuture<Result<Self::Success, Self::Error>>
            {
                Box::pin(#ident(context, arguments))
            }
        }
        #(#conditions)*
        inventory::submit! {
            #registration
        }
    })
}

/// Decodes an operation's arguments from an object whose fields are those of the
/// struct in camel case, and declares that object's TypeScript type. The struct
/// can also be a value inside other arguments. `#[argument(default)]` gives a
/// field its default value when it is left out, and `#[argument(default = value)]`
/// gives it `value`. `#[argument(check = path)]` on the type names a function
/// that checks the rules between decoded fields. `#[argument(mutates = variant)]`
/// on a field names the `ProviderIdentity` variant that holds it: the operation
/// changes that provider, whose pending calls it may cancel. A field that the
/// type doesn't have is ignored, unless `#[argument(strict)]` on the type makes
/// it an error.
///
/// An enum is only a value inside other arguments. One without fields is the
/// name of a variant in camel case. `#[argument(tag = "type")]` makes it an
/// object whose field `type` has that name, beside the fields of the variant or
/// of the one struct it holds.
#[proc_macro_derive(HostArguments, attributes(argument))]
pub fn host_arguments(item: TokenStream) -> TokenStream {
    expand_arguments(parse_macro_input!(item as DeriveInput))
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

fn expand_arguments(input: DeriveInput) -> syn::Result<proc_macro2::TokenStream> {
    if !input.generics.params.is_empty() {
        return Err(syn::Error::new_spanned(
            input.generics,
            "host arguments cannot be generic",
        ));
    }
    let ident = input.ident;
    let mut check = None;
    let mut tag = None;
    let mut strict = false;
    for attribute in &input.attrs {
        if attribute.path().is_ident("argument") {
            attribute.parse_nested_meta(|meta| {
                if meta.path.is_ident("check") {
                    check = Some(meta.value()?.parse::<syn::Path>()?);
                } else if meta.path.is_ident("tag") {
                    tag = Some(meta.value()?.parse::<LitStr>()?);
                } else if meta.path.is_ident("strict") {
                    strict = true;
                } else {
                    return Err(meta.error("expected check, strict or tag"));
                }
                Ok(())
            })?;
        }
    }
    let check = check.map(|check| quote! { #check(&value)?; });
    let fields = match (input.data, tag) {
        (
            syn::Data::Struct(syn::DataStruct {
                fields: syn::Fields::Named(fields),
                ..
            }),
            None,
        ) => ArgumentFields::parse(fields)?,
        (syn::Data::Enum(data), Some(tag)) => {
            return expand_tagged_argument(&ident, data, &tag.value(), strict, check);
        }
        (syn::Data::Enum(data), None) if check.is_none() && !strict => {
            return expand_named_argument(&ident, data);
        }
        _ => {
            return Err(syn::Error::new_spanned(
                ident,
                "HostArguments requires a struct with named fields or an enum",
            ));
        }
    };
    let ArgumentFields {
        names,
        decoders,
        types,
        mutates,
    } = fields;
    let provider_mutation = mutates.map(|(variant, field)| {
        quote! {
            fn provider_mutation(&self) -> Option<::knot_protocol::ProviderIdentity> {
                Some(::knot_protocol::ProviderIdentity::#variant(self.#field))
            }
        }
    });
    let definition = quote! { ::knot_protocol::arguments::object_type(&[#(#types),*]) };
    let check_fields = strict
        .then(|| quote! { ::knot_protocol::arguments::check_fields(reader, &[#(#names),*])?; });
    Ok(quote! {
        impl ::knot_protocol::arguments::ArgumentValue for #ident {
            fn decode(
                reader: &mut dyn ::knot_protocol::arguments::ValueReader,
            ) -> Result<Self, ::knot_protocol::declarations::DecodeError> {
                ::knot_protocol::arguments::expect_record(reader)?;
                #check_fields
                let value = Self { #(#decoders),* };
                #check
                Ok(value)
            }
            fn typescript(types: &mut ::knot_protocol::arguments::NamedTypes) -> String {
                let definition = #definition;
                types.declare(stringify!(#ident), definition)
            }
        }
        impl ::knot_protocol::declarations::HostArguments for #ident {
            fn decode(
                reader: &mut dyn ::knot_protocol::arguments::ValueReader,
            ) -> Result<Self, ::knot_protocol::declarations::DecodeError> {
                ::knot_protocol::arguments::decode_named(reader, &[#(#names),*])
            }
            fn typescript(
                types: &mut ::knot_protocol::arguments::NamedTypes,
            ) -> Option<String> {
                Some(#definition)
            }
            #provider_mutation
        }
    })
}

/// The camel-case names of some fields, the initializers that decode them, and
/// the expressions of their TypeScript declarations.
struct ArgumentFields {
    names: Vec<String>,
    decoders: Vec<proc_macro2::TokenStream>,
    types: Vec<proc_macro2::TokenStream>,
    /// The variant and the field of the provider the operation changes.
    mutates: Option<(syn::Ident, syn::Ident)>,
}

impl ArgumentFields {
    fn parse(fields: syn::FieldsNamed) -> syn::Result<Self> {
        let mut parsed = Self {
            names: Vec::new(),
            decoders: Vec::new(),
            types: Vec::new(),
            mutates: None,
        };
        for field in fields.named {
            let ident = field.ident.as_ref().unwrap();
            let mut has_default = false;
            let mut default = None;
            for attribute in &field.attrs {
                if attribute.path().is_ident("argument") {
                    attribute.parse_nested_meta(|meta| {
                        if meta.path.is_ident("mutates") {
                            parsed.mutates = Some((meta.value()?.parse()?, ident.clone()));
                            return Ok(());
                        }
                        if !meta.path.is_ident("default") {
                            return Err(meta.error("expected default or mutates"));
                        }
                        has_default = true;
                        if meta.input.peek(syn::Token![=]) {
                            default = Some(meta.value()?.parse::<syn::Expr>()?);
                        }
                        Ok(())
                    })?;
                }
            }
            let ty = &field.ty;
            let name = camel_case(&syn::ext::IdentExt::unraw(ident).to_string());
            let decoder = match (has_default, default) {
                (_, Some(value)) => quote! {
                    decode_field::<Option<#ty>>(reader, #name)?.unwrap_or(#value)
                },
                (true, None) => quote! { decode_field_or_default(reader, #name)? },
                (false, None) => quote! { decode_field(reader, #name)? },
            };
            parsed
                .decoders
                .push(quote! { #ident: ::knot_protocol::arguments::#decoder });
            parsed.types.push(quote! {
                ::knot_protocol::arguments::field_type::<#ty>(types, #name, #has_default)
            });
            parsed.names.push(name);
        }
        Ok(parsed)
    }
}

/// An enum whose value is the name of a variant.
fn expand_named_argument(
    ident: &syn::Ident,
    data: syn::DataEnum,
) -> syn::Result<proc_macro2::TokenStream> {
    let mut variants = Vec::new();
    let mut names = Vec::new();
    for variant in data.variants {
        if !matches!(variant.fields, syn::Fields::Unit) {
            return Err(syn::Error::new_spanned(
                variant,
                "an enum with fields needs a tag",
            ));
        }
        names.push(variant_name(&variant.ident));
        variants.push(variant.ident);
    }
    let problem = expected_names(&names);
    let typescript = quoted(&names).join(" | ");
    Ok(quote! {
        impl ::knot_protocol::arguments::ArgumentValue for #ident {
            fn decode(
                reader: &mut dyn ::knot_protocol::arguments::ValueReader,
            ) -> Result<Self, ::knot_protocol::declarations::DecodeError> {
                match reader.text().as_deref() {
                    #(Some(#names) => Ok(Self::#variants),)*
                    _ => Err(::knot_protocol::declarations::DecodeError::invalid(#problem)),
                }
            }
            fn typescript(_: &mut ::knot_protocol::arguments::NamedTypes) -> String {
                #typescript.into()
            }
        }
    })
}

/// An enum whose value is an object that names its variant in the field `tag`.
fn expand_tagged_argument(
    ident: &syn::Ident,
    data: syn::DataEnum,
    tag: &str,
    strict: bool,
    check: Option<proc_macro2::TokenStream>,
) -> syn::Result<proc_macro2::TokenStream> {
    let mut names = Vec::new();
    let mut decoders = Vec::new();
    let mut types = Vec::new();
    for variant in data.variants {
        let name = variant_name(&variant.ident);
        let variant_ident = &variant.ident;
        let tag_type = format!("{tag}: \"{name}\";");
        let check_fields = |fields: &[String]| {
            strict.then(|| {
                quote! { ::knot_protocol::arguments::check_fields(reader, &[#tag, #(#fields),*])?; }
            })
        };
        match variant.fields {
            syn::Fields::Unit => {
                let check_fields = check_fields(&[]);
                decoders.push(quote! {{ #check_fields Self::#variant_ident }});
                types.push(quote! {
                    ::knot_protocol::arguments::object_type(&[#tag_type.into()])
                });
            }
            syn::Fields::Named(fields) => {
                let fields = ArgumentFields::parse(fields)?;
                let check_fields = check_fields(&fields.names);
                let (field_decoders, field_types) = (fields.decoders, fields.types);
                decoders
                    .push(quote! {{ #check_fields Self::#variant_ident { #(#field_decoders),* } }});
                types.push(quote! {
                    ::knot_protocol::arguments::object_type(
                        &[#tag_type.into(), #(#field_types),*]
                    )
                });
            }
            syn::Fields::Unnamed(fields) if fields.unnamed.len() == 1 && !strict => {
                let ty = &fields.unnamed[0].ty;
                decoders.push(quote! {
                    Self::#variant_ident(
                        <#ty as ::knot_protocol::arguments::ArgumentValue>::decode(reader)?
                    )
                });
                types.push(quote! {
                    format!(
                        "{{ {} }} & {}",
                        #tag_type,
                        <#ty as ::knot_protocol::arguments::ArgumentValue>::typescript(types),
                    )
                });
            }
            syn::Fields::Unnamed(fields) => {
                return Err(syn::Error::new_spanned(
                    fields,
                    "a variant holds named fields, or one struct unless it is strict",
                ));
            }
        }
        names.push(name);
    }
    let problem = expected_names(&names);
    Ok(quote! {
        impl ::knot_protocol::arguments::ArgumentValue for #ident {
            fn decode(
                reader: &mut dyn ::knot_protocol::arguments::ValueReader,
            ) -> Result<Self, ::knot_protocol::declarations::DecodeError> {
                ::knot_protocol::arguments::expect_record(reader)?;
                let name: String = ::knot_protocol::arguments::decode_field(reader, #tag)?;
                let value = match name.as_str() {
                    #(#names => #decoders,)*
                    _ => {
                        return Err(::knot_protocol::declarations::DecodeError::invalid(#problem)
                            .within(#tag));
                    }
                };
                #check
                Ok(value)
            }
            fn typescript(types: &mut ::knot_protocol::arguments::NamedTypes) -> String {
                types.declare_nested(stringify!(#ident), |types| {
                    [#(#types),*].join(" | ")
                })
            }
        }
    })
}

/// A variant's name in camel case.
fn variant_name(ident: &syn::Ident) -> String {
    let name = ident.to_string();
    let mut letters = name.chars();
    letters
        .next()
        .map(|first| first.to_ascii_lowercase())
        .into_iter()
        .chain(letters)
        .collect()
}

fn quoted(names: &[String]) -> Vec<String> {
    names.iter().map(|name| format!("\"{name}\"")).collect()
}

/// The problem of a value that is none of `names`: `must be "a", "b" or "c"`.
fn expected_names(names: &[String]) -> String {
    let names = quoted(names);
    match names.split_last() {
        Some((last, [])) => format!("must be {last}"),
        Some((last, others)) => format!("must be {} or {last}", others.join(", ")),
        None => "has no valid value".into(),
    }
}

fn camel_case(name: &str) -> String {
    let mut words = name.trim_start_matches("r#").split('_');
    let mut result = words.next().unwrap_or_default().to_owned();
    for word in words {
        let mut letters = word.chars();
        result.extend(letters.next().map(|first| first.to_ascii_uppercase()));
        result.push_str(letters.as_str());
    }
    result
}

/// Encodes the type as the JSON it serializes to.
#[proc_macro_derive(HostSuccess)]
pub fn host_success(item: TokenStream) -> TokenStream {
    expand_success(parse_macro_input!(item as DeriveInput))
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

fn expand_success(input: DeriveInput) -> syn::Result<proc_macro2::TokenStream> {
    if !input.generics.params.is_empty() {
        return Err(syn::Error::new_spanned(
            input.generics,
            "derived host successes cannot be generic",
        ));
    }
    let ident = input.ident;
    Ok(quote! {
        impl ::knot_protocol::declarations::HostSuccess for #ident {
            fn encode(self) -> ::core::result::Result<
                ::knot_protocol::declarations::EncodedValue,
                ::knot_protocol::declarations::DecodeError,
            > {
                ::knot_protocol::declarations::encode_json(self)
            }
        }
    })
}

/// Maps each variant to a stable code and message, or with
/// `#[error(transparent)]` to those of the error it holds.
///
/// `#[from]` on a transparent variant converts from the error it holds, and
/// `#[from(Other)]` also from `Other`, which converts into that error.
#[proc_macro_derive(HostError, attributes(error, from))]
pub fn host_error(item: TokenStream) -> TokenStream {
    expand_error(parse_macro_input!(item as DeriveInput))
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

fn expand_error(input: DeriveInput) -> syn::Result<proc_macro2::TokenStream> {
    if !input.generics.params.is_empty() {
        return Err(syn::Error::new_spanned(
            input.generics,
            "host errors cannot be generic",
        ));
    }
    let syn::Data::Enum(data) = input.data else {
        return Err(syn::Error::new_spanned(
            input.ident,
            "HostError requires an enum",
        ));
    };
    let mut arms = Vec::new();
    let mut codes = Vec::new();
    let mut code_arms = Vec::new();
    let mut conversions = Vec::new();
    let error = &input.ident;
    let mut seen = std::collections::BTreeSet::new();
    for variant in data.variants {
        let mut code = None;
        let mut message = None;
        let mut transparent = false;
        let mut from = None;
        for attribute in &variant.attrs {
            if attribute.path().is_ident("error") {
                attribute.parse_nested_meta(|meta| {
                    if meta.path.is_ident("code") {
                        code = Some(meta.value()?.parse::<LitStr>()?);
                    } else if meta.path.is_ident("message") {
                        message = Some(meta.value()?.parse::<LitStr>()?);
                    } else if meta.path.is_ident("transparent") {
                        transparent = true;
                    } else {
                        return Err(meta.error("expected code, message, or transparent"));
                    }
                    Ok(())
                })?;
            } else if attribute.path().is_ident("from") {
                let sources = match &attribute.meta {
                    syn::Meta::Path(_) => Default::default(),
                    _ => attribute.parse_args_with(
                        syn::punctuated::Punctuated::<syn::Type, syn::Token![,]>::parse_terminated,
                    )?,
                };
                from = Some(sources);
            }
        }
        let ident = &variant.ident;
        if from.is_some() && !transparent {
            return Err(syn::Error::new_spanned(
                &variant,
                "#[from] requires a transparent error",
            ));
        }
        if transparent {
            let syn::Fields::Unnamed(fields) = &variant.fields else {
                return Err(syn::Error::new_spanned(
                    &variant,
                    "transparent errors require one unnamed field",
                ));
            };
            if fields.unnamed.len() != 1 || code.is_some() || message.is_some() {
                return Err(syn::Error::new_spanned(
                    &variant,
                    "transparent errors require one field and no code or message",
                ));
            }
            let ty = &fields.unnamed[0].ty;
            if let Some(sources) = from {
                conversions.push(quote! {
                    impl ::core::convert::From<#ty> for #error {
                        fn from(error: #ty) -> Self {
                            Self::#ident(error)
                        }
                    }
                });
                for source in sources {
                    conversions.push(quote! {
                        impl ::core::convert::From<#source> for #error {
                            fn from(error: #source) -> Self {
                                Self::#ident(error.into())
                            }
                        }
                    });
                }
            }
            code_arms.push(
                quote! { Self::#ident(error) => ::knot_protocol::declarations::HostError::code(error) },
            );
            arms.push(quote! { Self::#ident(error) => ::knot_protocol::declarations::HostError::into_failure(error) });
            codes.push(
                quote! { result.extend(<#ty as ::knot_protocol::declarations::HostError>::codes()); },
            );
            continue;
        }
        let code = code.ok_or_else(|| {
            syn::Error::new_spanned(&variant, "an explicit stable error code is required")
        })?;
        let message = message.ok_or_else(|| {
            syn::Error::new_spanned(&variant, "an explicit diagnostic message is required")
        })?;
        if code.value().is_empty() || !seen.insert(code.value()) {
            return Err(syn::Error::new_spanned(
                code,
                "error codes must be nonempty and unique",
            ));
        }
        let (pattern, details) = match &variant.fields {
            syn::Fields::Unit => (quote! { Self::#ident }, quote! { serde_json::Value::Null }),
            syn::Fields::Named(fields) => {
                let names = fields
                    .named
                    .iter()
                    .map(|field| field.ident.as_ref().unwrap())
                    .collect::<Vec<_>>();
                let keys = names
                    .iter()
                    .map(|name| name.to_string())
                    .collect::<Vec<_>>();
                (
                    quote! { Self::#ident { #(#names),* } },
                    quote! { serde_json::json!({ #(#keys: #names),* }) },
                )
            }
            _ => {
                return Err(syn::Error::new_spanned(
                    &variant,
                    "use named details or a transparent composed error",
                ));
            }
        };
        let code_pattern = match &variant.fields {
            syn::Fields::Unit => quote! { Self::#ident },
            _ => quote! { Self::#ident { .. } },
        };
        code_arms.push(quote! { #code_pattern => #code });
        let diagnostic = if message.value().contains('{') {
            quote! { format!(#message) }
        } else {
            quote! { #message.into() }
        };
        arms.push(
            quote! { #pattern => ::knot_protocol::declarations::HostFailure {
                code: #code, message: #diagnostic, details: #details,
            } },
        );
        codes.push(quote! { result.push(#code); });
    }
    Ok(quote! {
        #(#conversions)*
        impl ::knot_protocol::declarations::HostError for #error {
            fn code(&self) -> &'static str {
                match self { #(#code_arms),* }
            }
            fn into_failure(self) -> ::knot_protocol::declarations::HostFailure {
                match self { #(#arms),* }
            }
            fn codes() -> Vec<&'static str> {
                let mut result = Vec::new();
                #(#codes)*
                result.sort_unstable();
                result.dedup();
                result
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_invalid_handler_shapes() {
        for function in [
            syn::parse_quote!(
                fn handler(context: Context, args: Args) -> Result<(), Error> {}
            ),
            syn::parse_quote!(
                async fn handler(context: &Context, args: Args) -> Result<(), Error> {}
            ),
            syn::parse_quote!(
                async fn handler<T>(context: Context, args: T) -> Result<(), Error> {}
            ),
            syn::parse_quote!(
                async fn handler(context: Context) -> Result<(), Error> {}
            ),
            syn::parse_quote!(
                async fn handler(context: Context, args: Args) -> () {}
            ),
        ] {
            assert!(expand_operation(syn::parse_quote!("example"), function).is_err());
        }
    }

    #[test]
    fn command_declarations_require_metadata_and_share_signature_validation() {
        for options in [
            quote! { "example", id = EXAMPLE, participant = Editor },
            quote! { "example", title = "Example", participant = Editor },
            quote! { "example", title = "Example", id = EXAMPLE },
            quote! { "example", title = "Example", id = EXAMPLE, participant = Editor, unknown = value },
            quote! { "example", title = "Example", id = EXAMPLE, participant = Editor, palette = "no" },
        ] {
            assert!(syn::parse2::<CommandOptions>(options).is_err());
        }
        let options = syn::parse2::<CommandOptions>(quote! {
            "example", title = "Example", id = EXAMPLE, participant = Editor
        })
        .unwrap();
        assert!(
            expand_handler(
                options.name.to_token_stream(),
                syn::parse_quote!(
                    fn example(context: Context, args: Args) -> Result<(), Error> {}
                ),
                Some(options)
            )
            .is_err()
        );
        let options = syn::parse2::<CommandOptions>(quote! {
            "example", title = "Example", description = "Does the example.", palette = false,
            keywords = ["one", "two"], icon = "copy", when = ["a", "!view:editor"], id = EXAMPLE,
            participant = Editor, claim = claim_example
        })
        .unwrap();
        let expanded = expand_handler(
            options.name.to_token_stream(),
            syn::parse_quote!(
                async fn example(context: Context, args: Args) -> Result<(), Error> {}
            ),
            Some(options),
        )
        .unwrap()
        .to_string();
        assert!(expanded.contains("inventory :: submit !"));
        assert!(expanded.contains("AsyncHandler"));
        assert!(expanded.contains("CommandDescriptor :: new"));
        assert!(expanded.contains("claim_example"));
        assert!(expanded.contains("description : Some (\"Does the example.\")"));
        assert!(expanded.contains("palette : false"));
        assert!(expanded.contains("keywords : & [\"one\" , \"two\"]"));
        assert!(expanded.contains("icon : Some (\"copy\")"));
        assert!(expanded.contains("when : & [\"a\" , \"!view:editor\"]"));
        assert!(expanded.contains("const EXAMPLE"));
    }

    #[test]
    fn when_must_be_a_list_of_text() {
        assert!(
            syn::parse2::<CommandOptions>(quote! {
                "example", title = "Example", when = "a", id = EXAMPLE, participant = Editor
            })
            .is_err()
        );
    }

    #[test]
    fn keywords_must_be_a_list_of_text() {
        assert!(
            syn::parse2::<CommandOptions>(quote! {
                "example", title = "Example", keywords = "one", id = EXAMPLE, participant = Editor
            })
            .is_err()
        );
    }

    #[test]
    fn a_command_named_by_a_constant_takes_no_id_and_defines_no_constant() {
        assert!(
            syn::parse2::<CommandOptions>(quote! {
                names::EXAMPLE, title = "Example", id = EXAMPLE, participant = Editor
            })
            .is_err()
        );
        let options = syn::parse2::<CommandOptions>(quote! {
            names::EXAMPLE, title = "Example", participant = Editor
        })
        .unwrap();
        let expanded = expand_handler(
            options.name.to_token_stream(),
            syn::parse_quote!(
                async fn example(context: Context, args: Args) -> Result<(), Error> {}
            ),
            Some(options),
        )
        .unwrap()
        .to_string();
        assert!(expanded.contains("enum __command_EXAMPLE"));
        assert!(expanded.contains("const NAME : & 'static str = names :: EXAMPLE"));
        assert!(!expanded.contains("const EXAMPLE"));
    }

    #[test]
    fn rejects_argument_shapes_without_named_fields_and_unknown_options() {
        for declaration in [
            syn::parse_quote!(
                enum Arguments {
                    One { value: String },
                }
            ),
            syn::parse_quote!(
                #[argument(tag = "type")]
                enum Arguments {
                    One(String, String),
                }
            ),
            syn::parse_quote!(
                #[argument(tag = "type")]
                struct Arguments {
                    value: String,
                }
            ),
            syn::parse_quote!(
                struct Arguments(String);
            ),
            syn::parse_quote!(
                struct Arguments<T> {
                    value: T,
                }
            ),
            syn::parse_quote!(
                struct Arguments {
                    #[argument(optional)]
                    value: String,
                }
            ),
            syn::parse_quote!(
                #[argument(default)]
                struct Arguments {
                    value: String,
                }
            ),
        ] {
            assert!(expand_arguments(declaration).is_err());
        }
    }

    #[test]
    fn rejects_errors_without_stable_codes_and_ambiguous_details() {
        for declaration in [
            syn::parse_quote!(
                enum Error {
                    Missing,
                }
            ),
            syn::parse_quote!(
                enum Error {
                    #[error(code = "Code")]
                    MissingMessage,
                }
            ),
            syn::parse_quote!(
                enum Error {
                    #[error(code = "Code", message = "message")]
                    Tuple(String),
                }
            ),
            syn::parse_quote!(
                enum Error {
                    #[error(transparent)]
                    Empty,
                }
            ),
            syn::parse_quote!(
                enum Error {
                    #[error(code = "Same", message = "first")]
                    First,
                    #[error(code = "Same", message = "second")]
                    Second,
                }
            ),
            syn::parse_quote!(
                enum Error {
                    #[error(code = "Code", message = "message")]
                    #[from]
                    NotTransparent,
                }
            ),
        ] {
            assert!(expand_error(declaration).is_err());
        }
    }
}
