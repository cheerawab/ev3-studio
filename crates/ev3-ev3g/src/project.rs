//! `.ev3` project container: `Project.lvprojx`, `Program.ev3p` framing, zip read/write.
//!
//! The boilerplate below is the XML shape of a project saved by EV3-G 1.4.5 (reference
//! template), with the content-editor Activity entries removed (VERIFIED.md: projects with
//! `Activity.x3a` crash EV3-G on open once the program is large).

use crate::xmlw::{esc, frame};
use std::io::{Cursor, Read, Write};

pub const PROGRAM_HEAD: &[&str] = &[
    r#"<?xml version="1.0" encoding="utf-8"?>"#,
    r#"<SourceFile Version="1.0.2.10" xmlns="http://www.ni.com/SourceModel.xsd">"#,
    r#"    <Namespace Name="Project">"#,
    r#"        <VirtualInstrument IsTopLevel="false" IsReentrant="false" Version="1.0.2.0" OverridingModelDefinitionType="X3VIDocument" xmlns="http://www.ni.com/VirtualInstrument.xsd">"#,
    r#"            <FrontPanel>"#,
    r#"                <fpruntime:FrontPanelCanvas xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation" xmlns:x="http://schemas.microsoft.com/winfx/2006/xaml" xmlns:fpruntime="clr-namespace:NationalInstruments.LabVIEW.FrontPanelRuntime;assembly=NationalInstruments.LabVIEW.FrontPanelRuntime" xmlns:Model="clr-namespace:NationalInstruments.SourceModel.Designer;assembly=NationalInstruments.SourceModel" x:Name="FrontPanel" Model:DesignerSurfaceProperties.CanSnapToObjects="True" Model:DesignerSurfaceProperties.SnapToObjects="True" Model:DesignerSurfaceProperties.ShowSnaplines="True" Model:DesignerSurfaceProperties.ShowControlAdorners="True" Width="640" Height="480" />"#,
    r#"            </FrontPanel>"#,
    r#"            <BlockDiagram Name="__RootDiagram__">"#,
];

pub const PROGRAM_TAIL: &[&str] = &[
    r#"            </BlockDiagram>"#,
    r#"            <Icon>"#,
    r##"                <Model0:IconPanel xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation" xmlns:x="http://schemas.microsoft.com/winfx/2006/xaml" xmlns:Model0="clr-namespace:NationalInstruments.LabVIEW.VI.Design;assembly=NationalInstruments.LabVIEW.VI.SourceModel" xmlns:fpruntime="clr-namespace:NationalInstruments.LabVIEW.FrontPanelRuntime;assembly=NationalInstruments.LabVIEW.FrontPanelRuntime" Height="56" Width="56" Background="#FFE0E0E0">"##,
    r#"                    <fpruntime:AnimationProperties.Animations>"#,
    r#"                        <fpruntime:AnimationsContainer />"#,
    r#"                    </fpruntime:AnimationProperties.Animations>"#,
    r#"                    <fpruntime:EventProperties.Events>"#,
    r#"                        <fpruntime:EventContainer />"#,
    r#"                    </fpruntime:EventProperties.Events>"#,
    r#"                </Model0:IconPanel>"#,
    r#"            </Icon>"#,
    r#"        </VirtualInstrument>"#,
    r#"    </Namespace>"#,
    r#"</SourceFile>"#,
];

/// Program.ev3p text from the lines of the root block diagram.
pub fn program_file(diagram_lines: Vec<String>) -> String {
    let mut lines: Vec<String> = PROGRAM_HEAD.iter().map(|s| s.to_string()).collect();
    lines.extend(diagram_lines);
    lines.extend(PROGRAM_TAIL.iter().map(|s| s.to_string()));
    frame(&lines)
}

/// Project.lvprojx for the given programs (file names like `Program.ev3p`) and variables
/// (`name`, `X3Numeric|X3NumericArray|X3Boolean|X3String`).
pub fn project_file(programs: &[String], variables: &[(String, String)]) -> String {
    let mut l: Vec<String> = vec![];
    let mut push = |s: &str| l.push(s.to_string());
    push(r#"<?xml version="1.0" encoding="utf-8"?>"#);
    push(r#"<SourceFile Version="1.0.2.10" xmlns="http://www.ni.com/SourceModel.xsd">"#);
    push(r#"    <Namespace Name="Default">"#);
    push(r#"        <Project xmlns="http://www.ni.com/Project.xsd">"#);
    push(r#"            <Target DocumentTypeIdentifier="VIVMTarget" Name="VI\ Virtual\ Machine">"#);
    push(
        r#"                <ProjectReference ReferenceName="NationalInstruments.VI.VirtualMachine.Runtime, Version=0.0.0.0" ReferencePath="" />"#,
    );
    push(
        r#"                <ProjectReference ReferenceName="NationalInstruments.LabVIEW.CoreRuntime, Version=0.0.0.0" ReferencePath="" />"#,
    );
    for p in programs {
        l.push(format!(
            r#"                <SourceFileReference StoragePath="{0}" RelativeStoragePath="{0}" OverridingDocumentTypeIdentifier="X3VIDocument" DocumentTypeIdentifier="NationalInstruments.LabVIEW.VI.Modeling.VirtualInstrument" Name="{1}" />"#,
            esc(p),
            esc(&crate::recipes::escape_name(p))
        ));
    }
    let mut push = |s: &str| l.push(s.to_string());
    push(
        r#"                <DefinitionReference DocumentTypeIdentifier="NationalInstruments.X3.App.X3FolderLoaderDefinition" Name="vi\.lib_" Bindings="Envoy,DefinitionReference,EmbeddedReference" />"#,
    );
    push(
        r#"                <DefinitionReference DocumentTypeIdentifier="NationalInstruments.ExternalFileSupport.Modeling.ExternalFileType" Name="___ProjectTitle" Bindings="Envoy,DefinitionReference,EmbeddedReference,ProjectItemDragDropDefaultService" />"#,
    );
    push(
        r#"                <DefinitionReference DocumentTypeIdentifier="NationalInstruments.ExternalFileSupport.Modeling.ExternalFileType" Name="___CopyrightYear" Bindings="Envoy,DefinitionReference,EmbeddedReference,ProjectItemDragDropDefaultService" />"#,
    );
    push(
        r#"                <DefinitionReference DocumentTypeIdentifier="NationalInstruments.X3.App.X3FolderLoaderDefinition" Name="vi\.lib_PBR" Bindings="Envoy,DefinitionReference,EmbeddedReference" />"#,
    );
    push(r#"            </Target>"#);
    push(r#"            <ProjectSettings>"#);
    if variables.is_empty() {
        push(
            r#"                <NamedGlobalData xmlns="http://www.ni.com/X3NamedGlobalData.xsd" />"#,
        );
    } else {
        push(
            r#"                <NamedGlobalData xmlns="http://www.ni.com/X3NamedGlobalData.xsd">"#,
        );
        for (n, t) in variables {
            l.push(format!(
                r#"                    <Datum Name="{}" Kind="Variable" Type="{}" />"#,
                esc(n),
                esc(t)
            ));
        }
        l.push(r#"                </NamedGlobalData>"#.to_string());
    }
    let mut push = |s: &str| l.push(s.to_string());
    push(
        r#"                <ProjectOrigin Path="zh-Hans/Internal/FreePlayProgram.ev3" xmlns="http://www.ni.com/X3ProjectOrigin.xsd" />"#,
    );
    push(
        r#"                <DaisyChainMode On="False" xmlns="http://www.ni.com/X3ProjectPropertiesModel.xsd" />"#,
    );
    push(r#"            </ProjectSettings>"#);
    push(r#"        </Project>"#);
    push(r#"    </Namespace>"#);
    push(r#"    <Namespace Name="VI\ Virtual\ Machine">"#);
    push(r#"        <VIVMTarget xmlns="http://www.ni.com/VIVMTarget.xsd" />"#);
    push(r#"    </Namespace>"#);
    push(r#"    <Namespace Name="vi\.lib_">"#);
    push(r#"        <LoaderDefinition xmlns="http://www.ni.com/LoaderDefinition.xsd">"#);
    push(r#"            <Type>FolderLoaderDefinition</Type>"#);
    push(r#"            <Name>vi.lib_</Name>"#);
    push(r#"            <Location />"#);
    push(r#"        </LoaderDefinition>"#);
    push(r#"    </Namespace>"#);
    for f in ["___ProjectTitle", "___CopyrightYear"] {
        l.push(format!(r#"    <Namespace Name="{f}">"#));
        l.push(r#"        <ExternalFile xmlns="http://www.ni.com/ExternalFile.xsd">"#.to_string());
        l.push(format!(
            r#"            <RelativeStoragePath>{f}</RelativeStoragePath>"#
        ));
        l.push(r#"            <StoragePath></StoragePath>"#.to_string());
        l.push(r#"        </ExternalFile>"#.to_string());
        l.push(r#"    </Namespace>"#.to_string());
    }
    let mut push = |s: &str| l.push(s.to_string());
    push(r#"    <Namespace Name="vi\.lib_PBR">"#);
    push(r#"        <LoaderDefinition xmlns="http://www.ni.com/LoaderDefinition.xsd">"#);
    push(r#"            <Type>FolderLoaderDefinition</Type>"#);
    push(r#"            <Name>vi.lib_PBR</Name>"#);
    push(r#"            <Location />"#);
    push(r#"        </LoaderDefinition>"#);
    push(r#"    </Namespace>"#);
    push(r#"</SourceFile>"#);
    frame(&l)
}

/// Writes a zip with all files at the archive root (deflate, fixed timestamps).
pub fn write_zip(files: &[(String, Vec<u8>)]) -> Result<Vec<u8>, String> {
    let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    for (name, data) in files {
        z.start_file(name.as_str(), opts)
            .map_err(|e| e.to_string())?;
        z.write_all(data).map_err(|e| e.to_string())?;
    }
    let c = z.finish().map_err(|e| e.to_string())?;
    Ok(c.into_inner())
}

/// Reads every file of a zip (name, bytes) in archive order.
pub fn read_zip(bytes: &[u8]) -> Result<Vec<(String, Vec<u8>)>, String> {
    let mut a = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| e.to_string())?;
    let mut out = vec![];
    for i in 0..a.len() {
        let mut f = a.by_index(i).map_err(|e| e.to_string())?;
        if f.is_dir() {
            continue;
        }
        let mut data = vec![];
        f.read_to_end(&mut data).map_err(|e| e.to_string())?;
        out.push((f.name().to_string(), data));
    }
    Ok(out)
}

/// Variables declared in a Project.lvprojx (`NamedGlobalData`): (name, X3 type).
pub fn declared_variables(project_xml: &str) -> Result<Vec<(String, String)>, String> {
    let doc = roxmltree::Document::parse(crate::xmlw::strip_bom(project_xml))
        .map_err(|e| e.to_string())?;
    Ok(doc
        .descendants()
        .filter(|n| {
            n.has_tag_name("Datum") && n.attribute("Kind").unwrap_or("Variable") == "Variable"
        })
        .filter_map(|n| {
            Some((
                n.attribute("Name")?.to_string(),
                n.attribute("Type").unwrap_or("").to_string(),
            ))
        })
        .collect())
}

/// Program files referenced by a Project.lvprojx (StoragePath of `.ev3p` SourceFileReferences).
pub fn referenced_programs(project_xml: &str) -> Result<Vec<String>, String> {
    let doc = roxmltree::Document::parse(crate::xmlw::strip_bom(project_xml))
        .map_err(|e| e.to_string())?;
    Ok(doc
        .descendants()
        .filter(|n| n.has_tag_name("SourceFileReference"))
        .filter_map(|n| n.attribute("StoragePath"))
        .filter(|p| p.to_ascii_lowercase().ends_with(".ev3p"))
        .map(|s| s.to_string())
        .collect())
}
